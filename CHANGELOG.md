# Changelog

All notable changes to Vix are documented here. The format is based on
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this workspace aims to
follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

- Added: a test fails when a message spells a modified key (`Ctrl+O`, `C-c`, `^S`) that another keymap binds differently; the 38 strings that still do are listed for conversion, and the accessibility spec states the rule (T994, in part).
- Fixed: the second welcome message names the file explorer and focus keys of your keymap, and is left out in keymaps that bind neither to a single key (Emacs, Vi), instead of naming Ctrl B and Ctrl E, which run other commands there (T994, in part).
- Fixed: the first message names the command palette's key in your keymap (Alt+X in Emacs, Ctrl+Shift+P in VS Code) instead of always "Ctrl P", which is a different command in some keymaps; a keymap with no palette key is pointed to the Tools menu (T994, in part). `vix-keybindings` gains `key_for` and `key_label`.
- Changed: the **Open Remote** pickers read at most 4 MiB of `kubectl` or `wsl.exe` output, and say so when a listing is longer, instead of reading it whole (T1004, in part).
- Changed: an **OC** menu command or `devcontainer up` whose engine prints more than 64 MiB is refused instead of read whole into memory, and only the first 64 KiB of its error text is kept (T1004, in part). `vix-oci` gains `OciError::TooMuchOutput`.
- Changed: **Pipe Selection Through Command** and **Insert Command Output** refuse output larger than twice the text (and over 64 MiB), leaving the text unchanged with a message, and keep only the first 64 KiB of the command's error text (T1004, in part).
- Changed: cancelling a search in a remote workspace now stops the remote `rg` or `grep` at once, even while it prints nothing; before, it ran on until its next line. A line of its output is read only up to 64 KiB (T1003, T1004, in part).
- Fixed: a task or menu command whose output is not UTF-8 (Latin-1 text, a stray binary byte) no longer stops showing output at that line and hangs once it prints more; the bad bytes show as `�` and the command finishes. A line longer than 64 KiB is cut and ends in `…` (T1004, in part).
- Changed: on Linux, the Matrix helper's `secret-tool` calls are stopped after 120 seconds and read at most 64 KiB, and a failed write of the secret no longer leaves the process behind as a zombie (T1003, T1004, in part).
- Changed: a database `password_command` or keyring helper is stopped after 120 seconds and at most 64 KiB of its output is read, so a helper that hangs no longer hangs connecting (T1003, T1004, in part).
- Changed: the `ai_api_key_command` (and `secret-tool` on Linux) is stopped after 120 seconds and at most 64 KiB of its output is read, so a key helper that hangs no longer hangs an AI request (T1003, T1004, in part).
- Changed: the `hunspell -D` probe that finds dictionary folders is stopped after 5 seconds and reads at most 64 KiB, so a broken `hunspell` can no longer hang spell checking's start (T1003, T1004, in part).
- Changed: the Azure CLI call behind `{{$aadToken}}` is stopped after 60 seconds, and more than 64 KiB of output is refused; before, a hung `az` froze Vix with no limit (T1003, T1004, in part).
- Changed: Prettier output larger than twice the file (and over 64 MiB) is refused instead of read whole into memory, and only the first 64 KiB of its error text is kept (T1004, in part). `vix-format-tool` gains `PrettierError::TooMuchOutput`.
- Changed: a `direnv`, `mise` or project-environment detector that prints more than 4 MiB is treated as failed instead of being read whole into memory (T1004, in part).
- Changed: a language server you set in `lsp_servers` whose program is not installed is now named in Messages when its first file opens (for the languages Vix also knows built-in servers for, in a trusted local workspace), instead of only in the LSP status panel (T1002, in part).
- Changed: on Linux and macOS, opening a terminal when the shell in `SHELL` (or `/bin/sh`) does not exist now says which shell is missing and opens no empty tab (T1002, in part).
- Changed: opening a remote workspace when `ssh`, the container engine, `kubectl` or `wsl.exe` is not installed now says which program is missing, instead of "Could not open …: No such file or directory" (T1002, in part). `vix-authority` gains `RemoteTarget::local_program`.
- Changed: a task or command line that fails because a program it runs is not installed (the shell's exit code 127, or 9009 on Windows) now says so in its message, instead of only "exit 127" (T1002, in part).
- Changed: when a menu command needs a program that is not installed (jj, git, or a container engine), the message names it and says where to get it, instead of "Command failed: No such file or directory" (T1002, in part). [Outside programs](spec/external-programs/index.md).
- Contributors: [Outside programs](spec/external-programs/index.md) is the one contract for every program Vix starts (found in a stated order, a named message when missing, bounded in time and size, errors as data), with a row per family saying how far each follows it; `tui/tests/spawn_sites.rs` fails when a spawn site has no row or a row cites a message key that does not exist (T997, in part). The shortfalls it found are T1002–T1004.
- Contributors: a spec page may end with a `## Traps` section, what has bitten someone changing that code, each with the task or commit that found it; `scripts/notes` prints the traps and tests of the specs that own the files a branch touches, and `scripts/check-docs` keeps each section short and sourced (T1000). Eleven traps are seeded. [Testing](spec/test/index.md#traps-beside-the-code-t1000).
- Contributors: a branch may no longer add code smells (T995). `scripts/smell-ratchet`, a new gate step, compares the branch with its merge base with `main` and fails when a Rust file over 800 lines grew (or a file newly passes 800), or when the total of `.unwrap()`/`.expect(` calls, `allow`/`expect` attributes or `TODO`/`FIXME` comments without a task id grew, outside tests. A deliberate one is declared with `SMELL(reason)` on its line. The totals are in [Quality Metrics](docs/reference/quality-metrics.md). [Testing](spec/test/index.md#the-smell-ratchet-t995).
- Contributors: the gate's headless-examples step builds all 19 examples once and runs each executable (`scripts/run-examples`, the one list for `scripts/check` and `scripts/ci`), instead of 20 `cargo run` calls: 21 s to 13 s warm, 37 s to 26 s after a library change (T990). [CI](spec/ci/index.md#the-gate).
- Fixed: a Markdown file that is one very long paragraph (thousands of lines with no blank line) no longer takes hundreds of milliseconds to redraw after each keystroke (T977). Inline Markdown in such a paragraph is now parsed only around the rows on screen. [Syntax highlighting](crates/vix-editor-core/spec/syntax-highlighting/index.md#injections).
- Contributors: the chaos monkey's failure report now prints the full replay command, `--events` included, and `--slow MS` lists each slow event with its input and draw times.
- Security: `serde_json` 1.0.154 → 1.0.157 for RUSTSEC-2026-0649, RUSTSEC-2026-0650 and RUSTSEC-2026-0659, and `serde`, `serde_core` and `serde_derive` 1.0.229 (yanked) → 1.0.230, in the root, `gui/`, `fuzz/` and `matrix/` lockfiles.
- Process: the gate's GUI step (`scripts/check-gui`) no longer fails on a machine without `cmake`; like a missing GTK 4, it leaves out `vix-bui` (whose C library builds with CMake) and the umbrella `vix`, checks the rest and records the run as partial, naming each reason. [Local CI](spec/local-ci/index.md#the-gui-workspace-t974-implemented).
- Fixed: interactive Query Replace and Replace Once no longer loop or repeat on zero-width matches such as `$` or `(?m)^` (T985); buffer Replace All no longer marks a clean tab dirty or clears its preview/undo state on zero or no-op replacements, and switching Find to Replace with `Alt+H` respects **View → Read Only** (T989). [Find and replace](spec/find-and-replace/index.md).
- Fixed: **Replace in Files** now discovers matches added on disk for an open clean tab (T986) and matches multiline regular expressions consistently across files during candidate discovery (T987). [Find and replace](spec/find-and-replace/index.md#workspace-wide-search--replace).
- Fixed: **LSP → Revert Last Multi-File Edit** now restores a closed-edited file even after opening it in a clean writable tab, as long as neither the tab nor the file changed afterward (T988). [LSP spec](crates/vix-lsp/spec/index.md).
- Contributors: a study of [Romacs](https://github.com/romacs-org/romacs) (GNU Emacs rebuilt as a Lisp machine in Rust) in [`spec/lessons/romacs`](spec/lessons/romacs/index.md): what it does well, what Vix should adopt and not copy, the license risk (GPL-3.0-or-later, ideas only) and an honest comparison. Run RX in `tasks.md` (T994–T1001) adopts it: hints that name actions instead of keys, a merge-base ratchet on code smells, pinned Neovim and Emacs as behavior oracles, one contract for outside programs, the freeze while typing during bulk work, slope probes, traps beside the code, and a decision on shared files branches edit; a `plan.md` section and an Ideas backlog entry.
- Docs: one recording for each of the sixteen menus (`docs/demos/menu-*.tape`), shown one per row in the README and on the website home page (T984). The AI and OC recordings use stand-ins from `docs/demos/support/`, so no account or container engine is needed.

## [3.2.0] - 2026-12-05

- Fixed, on Windows: opening a folder with `vix <folder>` no longer gives paths the `\\?\` prefix, which broke worktree detection, typed paths in the file browser, CMake preset build folders and other features (T978). Folder trust and per-folder settings saved under the old form may be asked for again.
- Fixed, on Windows: a compound run configuration, or one with a `before` step, could skip the remaining steps when a step succeeded and still report success (T979).
- Fixed, on Windows: the subproject file finder listed nothing, `vix plugin install` refused a local folder (T980), and **Git → Edit Description…** did nothing (T981).
- Process: `scripts/publish` also requires a successful full CI run (`gh workflow run ci.yml --ref main`) for the commit, since a push run skips Windows and macOS (T982).
- Process: the local gate now formats, lints and tests the desktop GUIs (`gui/`), so release evidence covers them (T974). `VIX_GUI=0` skips them, which, like a missing GTK 4, leaves the run not release-qualifying. And `scripts/publish` now requires successful CI and Security runs on GitHub for the commit, while a bare `cargo publish` is refused its crates.io token (T975); `cargo yank` needs `CARGO_REGISTRY_CREDENTIAL_PROVIDER=cargo:token`. [Local CI](spec/local-ci/index.md#publishing-a-crate-t971-implemented).
- Process: a crate is published to crates.io only from a commit with release-qualifying gate evidence (T971). The new `scripts/publish` runs `cargo publish` only from a clean tree for which `scripts/attest --verify --release` passes, so a gate that skipped a check no longer qualifies. `AI_STATEMENT.md` §3 and §5 require it. [Publishing a crate](spec/local-ci/index.md#publishing-a-crate-t971-implemented).
- Changed: in a large (over 500 files) or remote workspace, **Replace in Files** and Structural Replace in Workspace now read the files in the background, so the editor stays responsive (T972). The status line says it is planning, Esc cancels, other keys are ignored until the preview opens, and the search that follows a replace runs in the background too. [Find and replace](spec/find-and-replace/index.md#responsiveness-t869-pq-08).
- Fixed: words added to the personal spelling dictionary at the same moment (two Vix windows) could end up joined on one line, so neither was recognized (T973).
- Fixed: **Replace in Files**, Structural Replace in Workspace and the editable search results no longer overwrite a file that is read-only on disk; it is skipped and named (T970). A file that cannot be read is reported as unreadable instead of as changed since the preview. And a file open in a tab that another program had since rewritten no longer conflicts on every try: it is planned from the file. [Find and replace](spec/find-and-replace/index.md).
- Fixed: the desktop GUIs now offer to recover an interrupted save, as the terminal editor does (T969). Before, the pre-save copy stayed in the recovery directory and nothing mentioned it. [GUI spec](gui/spec/index.md).
- Fixed, in the Large File Viewer: if the file was replaced while open, as log rotation does, a search read the new file and drew its hit on the old one; the view, line index and search now read the same open file. A newly typed search also looked only past the previous hit on the current line (T967). And on a file with very long lines, showing the cursor's line number could read most of the file on the interface thread (T968). [Large File Viewer](crates/vix-large-file/spec/index.md).
- Changed: when saving trims trailing whitespace or adds a final newline (both on by default), the open buffer now gets the same change, as one undo step (T966). Before, only the file changed while the buffer was marked saved, so the language server and Local History got the old text and undo history was lost on reopening. The first Undo after such a save brings the trimmed blanks back. Auto-save leaves the blanks on the line you are typing. [Trim on save](crates/vix-editor/spec/trim-on-save/index.md).
- Fixed: switching projects no longer carries the old project's task commands, command history or breakpoints into the new one, where they were then saved, overwriting the new project's own (T964).
- Fixed: when a file could not be opened, the cursor of whatever file you were in moved instead (T965). This affected bookmarks, search results, build errors, go-to-definition and every other "open and go to a line" command. Session restore also focuses the right file when an earlier one is gone, counts only files that opened, and no longer leaves no tab at all after you decline a large file. [Session restore](crates/vix-session/spec/index.md).
- Fixed: language-server edits now respect read-only files (T963). A rename or code action changed a tab locked with **View → Read Only**, and rewrote closed files under `read_only_paths` such as dependency sources; both are now skipped and named. A code-action preview also reads each file once, so the diff you review is what is checked and applied, and a file it cannot read is shown and left alone (T962). [Workspace edits](crates/vix-lsp/spec/index.md).
- Fixed: language-server edits (rename, code actions) no longer write wrong text (T959, T960, T961). A closed file with a byte-order mark had the wrong character edited on its first line, and could lose the mark; it is now decoded and written back as the editor would, UTF-16 included. Two edits at one position came out in reverse order, or one erased the other. A column past the end of a line removed the line break. And **LSP → Revert Last Multi-File Edit** after saving left the buffer marked saved although the file still held the edit; it is now unsaved whenever it differs from the file. [Workspace edits](crates/vix-lsp/spec/index.md), [edit plan](crates/vix-edit-plan/spec/index.md).
- Fixed: switching projects and **File → Close All Tabs** no longer discard unsaved text without asking (T957, T958). The recent-project chooser, opening a workspace file, switching git worktree, a remote that connects while you were typing, and Close All Tabs now ask about each unsaved tab, as Quit does; Cancel keeps every tab and stays where you are. Also fixed: answering "don't save" and then cancelling left that tab marked saved although its text differed from the file. [Tabs spec](crates/vix-editor/spec/tabs/index.md#asking-before-every-tab-closes).
- Security: TLS now offers the post-quantum hybrid key exchange `X25519MLKEM768` first (T954). Every TLS client Vix ships (the REST and FHIR client, AI providers, PostgreSQL and MySQL, IRC, HL7 over TLS and the Matrix helper) moved from the `ring` provider, which has no post-quantum algorithm, to `aws-lc-rs`; a peer without the hybrid still gets a classical group. `ring` is banned in `deny.toml` and no longer built. The HL7 reply tab shows the group negotiated (`TlsSession::key_exchange`). New tests read each client's `ClientHello`, and fail when a lock file gains a cryptography package the new [inventory](spec/post-quantum-cryptography/vix.md) does not name. Building from source now compiles `aws-lc-sys` (a C compiler is needed, as before). Cowork's key exchange is still classical (T955). This is not a claim that Vix is quantum-safe.
- Docs: twelve runnable library examples that check their own output (T828, seventh slice). New in `tui/examples/`: `scratch_undo` (drive the real `App`: a scratch buffer, typing, undo and redo through action ids), `action_catalog` (every dispatchable action id and catalog titles), `keymap_lookup` (a key, an Emacs chord, a Spacemacs leader sequence, every key bound to an action), `syntax_highlight` (Tree-sitter spans for a Rust string), `edit_plan_apply` (a multi-file `EditPlan` applied to an in-memory target, a stale edit skipped), `dependency_scan` (Cargo, npm and Go manifests with lock-file versions), `idle_frames` (the frame gate over a simulated idle minute; it counts frames, never time), `theme_catalog` (load the bundled themes, apply one, check its colors and contrast), `structural_replace`, `snippet_library`, `editorconfig_resolve` and `textops_transforms`; `i18n_lookup` now asserts too. Each asserts its own output, and the gate's "run headless examples (T505)" step, `scripts/ci` and the GitHub workflow run all thirteen. The new [examples index](tui/examples/index.md) lists every example with the API it shows and whether the gate runs it. [CI spec](spec/ci/index.md#the-gate).
- Fixed: **Edit → Surround** acts on every cursor and selection, not just the main one (T943). With several selections (Select All Occurrences, Split Selection into Lines, Add Cursor Above/Below) each is wrapped, or unwrapped when it already holds the pair, and each bare cursor gets the empty pair with the cursor inside, all as one undo step; later cursors move by the pairs inserted before them, on the same line too. The Org inline markers, Org emphasis and Org block wraps share the same code and gained the same. Found while writing the editing patterns (T828). [Surround spec](crates/vix-editor/spec/surround/index.md#several-selections).
- Docs: keymap cheat sheets and editing patterns (T828, sixth slice). `cargo run --example list_commands -p vix-tui -- --write` now also writes one cheat sheet per keymap, `docs/reference/cheat-sheet-<keymap>.md` (the [Apple cheat sheet](docs/reference/cheat-sheet-apple.md) and 13 more): every command the keymap gives a key, under the menu that holds it, with all of its keys (chords and the shared bindings included), and the commands no menu holds grouped by action id. They are generated from the keymap tables, the menus and the action catalog, and `tui/tests/cheat_sheets.rs` and the gate fail when one is stale. New [Editing Patterns](docs/patterns/index.md): turn a column of words into a quoted list, tidy a block of settings, repeat an edit with a macro, and rename a variable in one file, each with before and after text that `tui/tests/integration/patterns.rs` checks by running the steps, and with menu paths and action ids checked by `tui/tests/cookbook.rs`. Found while writing them: **Edit → Surround** wrapped only the main selection when there were several carets (fixed by T943, above), and the quoted-list pattern now uses it. [Test spec](spec/test/index.md#cheat-sheets-t828).
- Fixed: every desktop GUI (`vix-egui`, `vix-gpui`, `vix-iced`, `vix-gtk4`, `vix-slint`, `vix-bui`, `vix-zgui`) answers `--version` and `--help` like the terminal `vix` instead of opening a window (T942). `vix-egui --version` prints `vix-egui 3.1.0` (`--version --json` the same JSON as `vix`, with its own name), `--help` prints the same reference, both exit with status 0, and an unknown flag exits with status 2, all before the login shell, settings, the display or a window, so they work on a headless machine. `-V` and `-h` are the short forms, in the terminal `vix` too. Found by the GUI benchmark (T892), whose apps file now asks the front ends for their version. Library: `vix::cli::Cli::version_text`. [GUI spec](gui/spec/index.md#behavior-every-front-end-implements).
- Docs: an FAQ and three more tutorials (T828, fifth slice). [FAQ and Troubleshooting](docs/faq.md) is rewritten from the source and is now in the book: the old page named keys that do something else in the default keymap (`Ctrl+D` deletes forward, `Alt+G` opens the Git menu), a `[editor] font_size` table no setting reads, a `RUST_LOG` switch Vix does not have and a wrong macOS settings path. It now covers the settings files, a settings file with a TOML error, keymaps and keys a terminal keeps, language servers that do not start, colors, themes that do not appear, slowness (`stalls.log`, `VIX_PROFILE`), crashes, lost work, the network and AI off switches, and workspace trust. New tutorials: [16. Advanced Git](docs/tutorials/16-advanced-git/index.md) (reviewing a branch with line comments, interactive rebase, cherry-pick, the three-pane merge editor, worktrees, stashes), [17. Custom Themes](docs/tutorials/17-custom-themes/index.md) (the theme file and every slot, `theme = "auto"`, contrast, proposing a bundled theme) and [18. Extending Vix with a New Crate](docs/tutorials/18-extending-vix-with-a-crate/index.md) (a Morse converter from owner search and spec to the gate, its code built and tested on a real checkout). The Git and theme steps were run in Vix. `tui/tests/cookbook.rs` checks every menu path, key and action id on these four pages, as it does the cookbook's. [Configuration](docs/configuration/index.md) gave the macOS settings path as `~/Library/Application Support/rs.vix/`; it is `~/.config/vix/`.
- Contributors: outside-in numbers for the desktop GUIs (T892). `scripts/bench-compare --apps scripts/bench-guis.toml --project DIR` launches the release builds of `vix-egui` and `vix-gpui` and, on macOS, Zed and VS Code (AI features off, in a throwaway user data directory) on one folder and file, alternating, and records time to the first window, ready, CPU until ready, idle CPU, peak and settled memory of the whole process tree and quit time, with the machine, load and versions. An apps file can now write settings files into an app's fresh home (`files`) and mark an app stopped by force (`unmeasured`). `scripts/bench-editors --check` judges a GUI run against new `vix-egui` and `vix-gpui` cases in `scripts/bench-editors-budgets.json`. First results, every app included, in [Performance](docs/performance/index.md#desktop-guis-outside-in-t892-measured-2026-12-04): first window 443 ms (`vix-egui`), 969 ms (`vix-gpui`) and 402 ms (VS Code, quiet after 4.8 s); peak memory 139, 132 and 1,533 MiB; Zed was running and so not measured. [Test spec](spec/test/index.md#whole-app-budgets).
- Added: changelists, as in IntelliJ (T941). **Git → Changelists** (and the command palette) makes named changelists, moves a changed file into one (`m` in **Git → Changes…**, `n` there makes a new list), commits one list on its own, shelves and unshelves one, and deletes one. Once a named list exists, the changes panel shows each list's files under a `name (n)` header, the default list ("Changes") first. Committing a list stages exactly its files and opens the commit prompt with the list's name; it is refused, naming the files, while a file of another list is staged, so one commit never mixes lists. Shelving runs `git stash push --include-untracked -m "vix changelist: <list name>" -- <its files>` (`vix changelist (default)` for the default list, whatever the UI language), leaving every other change in place, and unshelving pops that stash back into the list. The lists are saved per workspace beside the session (a `changelists` key in `session.toml`), never in git. All 15 locales. The IDE parity ledger's changelists row (IDE-14) is now covered. Library: `vix_git::{Changelists, Changelist, ChangelistError, MAX_CHANGELIST_NAME, check_name, commit_blockers, shelf_message, shelf_name, find_shelf, SHELF_PREFIX, DEFAULT_SHELF_MESSAGE, stage_paths, stash_push_paths}`; `vix_session::{ChangelistRecord, CHANGELISTS_KEY}`, `Session::changelists`, `changelists_from`, `record_changelists`, `record_changelists_to`. [Git panel spec](crates/vix-git/spec/git-panel/index.md#changelists-t941).
- Contributors: visual regression for the terminal UI and a chaos run with files changing on disk (T831, eighth slice). New `styles_*` snapshots in `tui/tests/snapshots.rs` record each screen's colors and text attributes (a legend of the distinct cell styles, then the screen as a grid of their symbols), which the text snapshots cannot see: an opened Rust file in truecolor, 256 and 16 colors, the File menu, and the Nord theme; a one-unit change to a theme color fails them. `chaos_monkey --churn 1` rewrites, appends to, deletes, renames and replaces the workspace's files with generated contents (empty, CRLF, a byte-order mark, a very long line, thousands of lines, invalid UTF-8) while the random input runs, and has the app react at once through the new `App::check_file_changes` (the disk poll without its once-a-second throttle); `chaos.yml` runs it nightly and `scripts/check` runs a short smoke. [Test spec](spec/test/index.md#visual-regression-t831), [CI spec](spec/ci/index.md#chaos-monkey-t575).

- Contributors: the test that counts the cells a keystroke redraws no longer fails in a full test run (T940). Its counts never depended on time; they depended on the live theme, one process-wide value that every frame reads, and the menu test that hovers every **View → Theme** row previewed each theme between its frames. The tests that switch the live theme, and this one, now share one lock (`test_scratch::live_theme_lock`), and the crash-report test passes another test's panic on to the test harness instead of swallowing its message. Under load, 32 of 80 runs failed before and 0 of 80 after. [Test spec](spec/test/index.md#flaky-tests).
- Added: a dependency view (T939). **Project → Dependencies…** (palette **Project: Dependencies**) lists the dependencies your workspace declares: `Cargo.toml` with its workspace members (`dependencies`, `dev-dependencies`, `build-dependencies`, per-target tables and `[workspace.dependencies]`, with features, `optional`, path, git and `workspace = true` sources), `package.json` with its workspaces (`dependencies`, `devDependencies`, `peerDependencies`, `optionalDependencies`), `pyproject.toml` (PEP 621, PEP 735 groups and Poetry) and `go.mod` (direct and indirect requires), each with the version its lock file pins (`Cargo.lock`, `package-lock.json`, `pnpm-lock.yaml`, `uv.lock`, `poetry.lock`, `go.sum`). Enter opens the manifest at the declaring line. It reads local files only: no registry is asked and nothing is installed (all 15 locales). The IDE parity ledger's package-manager row (IDE-25) is now covered. Library: `vix_tasks::deps` (`scan`, `Dependency`, `Ecosystem`, `parse_cargo_manifest`, `parse_package_json`, `parse_pyproject`, `parse_go_mod`, `split_pep508`, `normalize_python`, `expand_members`). [Tasks spec](crates/vix-tasks/spec/index.md#dependency-view-t939).
- Security: CI scans the whole git history for secrets, and crash reports hide the working directory (T832, fifth slice). A new `secret-history` job in each forge's security workflow (GitHub, Codeberg, GitLab; every push to `main`, every pull request, weekly) runs `scripts/ci secret-history`, which runs `scripts/secret-scan-history` over every fetched commit and refuses a shallow clone, so a secret pushed from a clone without the opt-in hooks, or with `--no-verify`, is found even after a later commit deleted it. A crash report now replaces the folder Vix was started in with `<cwd>` as well as the home folder with `~`, so a backtrace path no longer names the project. The threat model adds a sandboxing study: what Vix starts, what Linux (Landlock, seccomp), macOS (Seatbelt, App Sandbox) and Windows (Job objects, AppContainer) could confine, and a recommendation left for a decision; nothing is sandboxed yet. [Threat model](docs/threat-model.md#sandboxing-study-t832), [CI spec](spec/ci/index.md#secret-scan-of-the-history-t832).
- Added: Code Cleanup on commit (T938), like the "before commit" checks of IntelliJ's commit dialog. With the new `cleanup_on_commit = true` setting (off by default; a settings bundle cannot turn it on), a commit from **Git → Changes…** first cleans up every fully staged file: trailing whitespace, blank lines at the end and the final newline, then Prettier when `prettier_languages` lists the language, and for a file open in a tab the language server's organize imports and formatting (a step with no answer in 3 seconds is skipped). Changed files are staged again, and Messages lists what changed. A file that also has unstaged changes, or unsaved edits in a tab, is skipped and named, so its unstaged hunks are never touched. All 15 locales. Library: `vix_git::cleanup_targets`, `CleanupTargets`; `vix_settings::CommitSettings` (`Settings::commit`). [Git panel spec](crates/vix-git/spec/git-panel/index.md#cleanup-before-commit-t938).
- Added: a three-pane merge editor for git conflicts (T937). **Git → Merge Editor…** (also in the command palette) opens a file a merge left conflicted with **Theirs** on the left, the **Result** in the middle and **Yours** on the right, and the common ancestor on demand (`v`). Vix reads the three versions from git's index and splits the file into changes; for each one take theirs (`t` or `←`), yours (`o` or `→`), both (`b`) or neither (`i`), undo a decision (`u`), move with `n`/`p` or `F7`/`Shift+F7`, and apply every non-conflicting change at once (`a`). Saving (`s`) writes the result, with markers for conflicts not decided yet, and when nothing is left it stages the file (`git add`) so git knows it is resolved. A gutter mark shows each change's state (`!` conflict, `~` not applied, `✓` decided). No default key. All 15 locales. Library: `vix_conflict_tool::merge` (`merge3`, `from_markers`, `MergeEditor`, `Chunk`, `Kind`, `Choice`, `Pane`, `PaneLine`, `State`), `vix_git::conflict_stages` and `ConflictStages`. [Conflict tool spec](crates/vix-conflict-tool/spec/index.md#merge-editor-t937), [Hunks and conflicts guide](docs/git-hunks-and-conflicts/index.md#the-merge-editor).
- Added: bookmark mnemonics, as in IntelliJ (T936). **Go → Bookmarks → Toggle Bookmark with Mnemonic…** (`bookmark.toggle_mnemonic`) gives the cursor line's bookmark a digit `0`–`9` or a letter `A`–`Z` with one key (adding the bookmark when the line has none; the same key again removes it; a mnemonic another bookmark held moves here), and **Go → Bookmarks → Go to Bookmark…** (`bookmark.goto_mnemonic`) jumps to the bookmark with the key pressed. **Bookmarks…** and the other location lists show a mnemonic as `[A] file:line`, and typing it in the list jumps there. Bookmarks and their mnemonics are now saved with the session (a `bookmarks` key beside the sessions in `session.toml`) and come back at startup and on a workspace switch. The IntelliJ keymaps bind IntelliJ's bookmark keys: `F11`, `Ctrl+F11` and `Shift+F11` (Windows), `Option+F3` and `Cmd+F3` (macOS, where `F3` stays Find Next), and in both `Ctrl+<digit>` to go to and `Ctrl+Shift+<digit>` to toggle a numbered bookmark, except `7` (`Ctrl+7` is Comment, since some terminals send it for `Ctrl+/`). The IDE parity ledger's bookmarks row (IDE-9) is now covered. All 15 locales. Library: `vix_session::BookmarkRecord`, `BOOKMARKS_KEY`, `Session::bookmarks`, `bookmarks_from`, `record_bookmarks`, `record_bookmarks_to`; `vix_action_catalog::dynamic_title_key`. [Navigation spec](spec/navigation/index.md#bookmarks), [Session spec](crates/vix-session/spec/index.md#bookmarks-t936), [IntelliJ upstream table](crates/vix-keymap-model/spec/upstream/index.md).
- Changed: one edit plan for every multi-file edit (T923). Replace in Files, Structural Replace in Workspace, the editable search results, a language server's workspace edits (rename, code actions, `workspace/applyEdit`) and a coding agent's file write now each build one `EditPlan` (files, whole text or ranges with their new text, a fingerprint of the text each change was planned from, creates, renames and deletes) and go through one apply path, which writes through the workspace authority or into open buffers, skips a file whose text changed since the plan was made and reports an outcome per file. Behavior is unchanged, except that a language-server edit or an accepted agent write now also refuses a file or buffer that changed between planning and applying. Library: the new `vix-edit-plan` crate (`EditPlan`, `FileOp`, `Change`, `Fingerprint`, `apply`, `Target`, `Outcome`). [Edit plan spec](crates/vix-edit-plan/spec/index.md).
- Contributors: the run status in `tasks.md` is generated (T888). The counts at the top of "Suggested execution order" (tasks ticked, partial and open, overall and per run heading, with the ids of the tasks left) sit between `<!-- status:start -->` and `<!-- status:end -->` and are rewritten by `cargo run --example list_commands -p vix-tui -- --write`; `tui/tests/task_status_block.rs` fails the gate when they are stale and names the command. A third checkbox, `- [~]`, marks a partial task (T718, T831 and T832 for now). [Test spec](spec/test/index.md#generated-run-status-t888).
- Docs: the [IDE parity page](spec/ide-parity/index.md) is now a checked ledger (T905). Each of its 30 features from Visual Studio and JetBrains IDEs has a status (covered, partial or won't), the Vix commands and tests that prove it, and what Vix leaves out; a new "Won't do" section says why Vix will not build a profiler, GUI designers and UML, a decompiler, its own code-analysis engine or settings sync. Checking every row moved bookmarks (no mnemonics), Code Cleanup (not run on commit), merging (no three-pane editor) and AI completion (no AI ranking of the list) from covered to partial. `tui/tests/ide_parity_ledger.rs` fails when a row names a command Vix does not have or a test that does not exist, a covered row has no test, or a partial or won't row gives no reason, and the [IDE parity guide](docs/ide-parity/index.md#how-vix-compares) shows the same statuses, generated by `cargo run --example list_commands -p vix-tui -- --write`.
- Changed: with a language server running, the scan for the files its watchers cover no longer pauses the editor every 3 seconds (T830). rust-analyzer and other servers ask to hear about changes to files nobody has open, and Vix walked the workspace for them on the thread that reads keys and draws: 24 ms in a checkout of about 1,000 Rust files, about 50 ms in a 10,000-file tree, every 3 seconds. The walk now runs on a worker thread and its changes reach the servers on the next poll; the editor pays about 10 µs. Measured, with the bytes a keystroke sends the terminal (a typed character about 170 bytes of a 6.8 KB screen, nothing while idle), in [Performance](docs/performance/index.md#file-watching-and-incremental-rendering-t830-measured-2026-12-03). Library: `vix_lsp_core::file_ops::WatchMatcher`, `vix_lsp::Lsp::watch_matcher`. [LSP spec](crates/vix-lsp/spec/index.md#file-operations-and-watched-files-t623).
- Contributors: agent skill budgets and an owner check (T927). `scripts/check-docs` fails when a `.claude/skills/*/SKILL.md` description is over 320 bytes, all of them together are over 4096 bytes, its `name` is not its directory, or the skill has no entry in the new skills index [`agents/skills.md`](agents/skills.md) (or the index names a skill that is gone), with a self-test on planted skills, an oversize description among them. `agents/workflow.md` adds a step before a new crate, module or responsibility: search for an existing owner and name it, or say none was found, in the commit body. [Test spec](spec/test/index.md#agent-skill-budgets-t927).
- Docs: the IntelliJ keymap parity table covers the 60 most-used IntelliJ actions in both IntelliJ keymaps (T926), up from 36: Run, Go to Implementation and Type Declaration, Quick Documentation, Parameter Info, Extend and Shrink Selection, Move Line, Optimize Imports, Next and Previous Error, File Structure, Call Hierarchy, Show Usages, Next and Previous Tab, Join Lines, fold and unfold, Select All Occurrences, the Project tool window and bookmarks join it, each with its key in IntelliJ's own keymap files at intellij-community `dbf3592016dc`, the Vix key and action, and a reason for every difference. `tui/tests/keymap_upstream.rs` now also fails when either keymap has fewer than 60 actions, an action is listed for one keymap only, or a row names an action Vix does not have, and the generated IntelliJ keybinding references end with the coverage figure (on IntelliJ's own key: 20 of 60 on Windows, 22 on macOS). No binding changed. [Keymap spec](crates/vix-keymap-model/spec/index.md#parity-with-upstream-t904-t926).
- Added: language server install hints, alternatives and additions (T907). When none of a language's built-in servers is installed, Messages says which command installs one (`rustup component add rust-analyzer`, `go install golang.org/x/tools/gopls@latest`, `npm install -g pyright`, …; all 15 locales), and **LSP → Restart Server** then looks the language up again, so the new server starts without reopening the workspace. A language with several servers runs the first one installed, and the new `[lsp_preferred]` setting picks another (`python = "basedpyright-langserver"`). Ruff (`ruff server`) runs beside the Python server in a project with `ruff.toml`, `.ruff.toml` or a `[tool.ruff]` table in `pyproject.toml`, and Biome (`biome lsp-proxy`) beside the TypeScript server in a project with `biome.json`; one the project uses that is not installed gets the same hint. A server named with a colon (`python:ruff`) is sent the part before it as its `languageId`, so your own `lsp_servers` can also run two servers for one language. Library: `vix_lsp::document_language_id`, `vix_lsp::defaults::{install_hint, Addition, Marker, ADDITIONS, additions_for, program_for_preferring}`, `Builtin::{choose, covered_by, resolve_preferring, suggested_program}`; `Settings::lsp_preferred`. [LSP spec](crates/vix-lsp/spec/index.md#built-in-servers).
- Fixed: a key pressed after opening an image is no longer lost (T935). The image library's terminal-graphics query read the terminal's answer on a thread of its own, and when the terminal never answered (tmux with no outer terminal, some terminals and pipes) that thread stayed blocked reading the terminal after the query gave up, so it took the next key and Vix waited for input that was gone. On Unix Vix now sends the same query and reads the answer itself, on the calling thread from the input the event loop reads, a byte at a time after a `poll` with a timeout: it stops at the end of the answer, gives up after 250 ms of silence (2 s at most), and leaves nothing reading; with no answer images use half blocks as before. The end-to-end image test no longer sends a key twice and fails with the old probe. [Editor spec](crates/vix-editor/spec/index.md#the-graphics-probe-t935).
- Security: no network without the user, checked (T891). `tui/tests/network_sites.rs` lists every place in the code that can open a network connection (the AI provider, the HTTP and FHIR client, the database drivers and their SSH tunnel, HL7, IRC, Cowork, Jupyter, the Matrix helper) with the user action that starts it, and fails on a new one or on a listed file that no longer connects; the sites that reach the network through a child process (`ssh`, `git`, ACP agents, `kubectl`, container engines, `az`) are named with their trigger and must be listed spawn sites. `scripts/network-capture` (opt-in) runs `vix` in a 120 × 40 terminal on a throwaway home folder and a git workspace with no input for ten minutes, watches every process it starts (`nettop` on macOS, `strace` or `ss` on Linux) and fails on any non-loopback connection, send or listener: the default build made none, on macOS or on Linux. A test-only `network-canary` feature plants a connection to a never-routed address two seconds after start-up, and both checks fail on it. `scripts/test-network-capture` checks the capture's parsers on canned output in the gate and CI. [Security spec](spec/security/index.md#no-network-without-the-user-t891).
- Changed: the terminal Vix draws a frame only when something it shows may have changed (T893). It used to redraw twice a second with no input; now an idle wake draws when the status line, a message, a buffer (reloaded from disk or auto-saved), an open overlay or the Clock box changed, when a language server, debug adapter, agent or other background answer arrived, or when something is in flight, and every wake still draws for a second after input. A test counts the frames of a real `App` over a simulated idle minute and fails above the first frames (an unconditional redraw draws 120). New `vix::frame_gate` (`FrameGate`, `Wake`, `draw_if_due`, `SETTLE`), `App::busy`, `App::frame_stamp`, `App::request_frame`. [App spec](tui/spec/index.md#drawing-only-when-something-changed-t893).
- Contributors: the end-to-end tests wait on a signal, not on time (T928). With the test-only `VIX_TEST_FRAME_FILE` set, `vix` appends `frame <n> keys <k>` to that file after every frame it draws (`k` the key presses read so far). `tui/tests/e2e_tmux.rs` reads it from a named pipe: it sends no key until Vix has read the last one, looks at the screen again after each frame, and takes the end of the pipe as Vix's exit; every fixed pause and the resent `Ctrl+Q` are gone (T935 removed the one watchdog, for the key a stray graphics-query reader could take). 111 of 111 runs passed at load averages up to 88. `spec/test` adds the rule that a new end-to-end test is first run with its action removed and seen to fail. [Test spec](spec/test/index.md#end-to-end-tests-wait-on-a-signal-t928), [Terminal shell spec](tui/spec/index.md#frame-signal-for-end-to-end-tests-t928).
- Contributors: the integration tests' terminals run `/bin/sh` instead of your `$SHELL` (T934). A test terminal used to start your interactive shell with its start-up files (a framework, language-manager hooks, completion setup), which under load took over 10 s and failed the terminal tests in a gate, and the tests' commands ended up in your shell history. Side by side under the same load (160 to 300), the terminal tests failed in 63 of 120 runs before and 0 of 120 after. The App's `terminal_shell` is set only by the tests. [Test spec](spec/test/index.md#flaky-tests).
- Dependencies: the Matrix helper moves to `matrix-sdk` 0.20 (with `ruma` 0.18 and `rusqlite` 0.41); it builds unchanged, and since 0.20 dropped `anymap2` and moved to `libsqlite3-sys` 0.39.1 (SQLite 3.54), `matrix/deny.toml` no longer ignores RUSTSEC-2026-0319 or RUSTSEC-2026-0459. The GUI workspace takes `fontique` 0.13 (`vix-bui`, `vix-egui`), `png` 0.18 (`vix-bui`'s screenshot feature) and the compatible updates Dependabot grouped (`anyhow`, `cairo-rs`, `jiff` 1.1, `keyring-core` 1.1, `regex`, `sysinfo` 0.40.5, `trash` 5.4, `ureq` 3.5.2, `uuid` 1.29.3 and others), all without code changes. `pin-project-lite` moves to 0.2.19 in all four lockfiles because 0.2.17 and 0.2.18 were yanked, which `cargo deny` refuses. The Nix packaging check uses `cachix/install-nix-action` v32 (Nix 2.36; the only breaking change drops Intel Macs, and the job runs on Ubuntu).
- Fixed: opening a fresh clone no longer costs every launch a full re-hash of the repository (T933). Vix's `git status` runs take no optional locks (T800b), so they never saved what they learned, and in a fresh clone (files no older than the index) git hashed every file on every status: about 1 s of CPU and an 84 MiB peak per launch on a 7,450-file repository until you ran `git status` yourself. Now the first status of a repository in a session refreshes such an index once, when at least 1,000 entries or 16 MiB of files need it: git hashes a private copy of the index, and Vix installs it under `index.lock` the way git does, only if no git command holds the lock and the index has not changed meanwhile, so the lock is held for one file write rather than for the hashing and your own `git add` beside Vix still never fails on it. On fresh clones of this repository each status went from 0.28 s of CPU and a 25 MiB peak to 0.04 s and 10 MiB. New `vix_git::refresh_racy_index`, `racy_entries`, `IndexRefresh`, `RacyEntries`. [Git spec](crates/vix-git/spec/index.md#the-racily-clean-index-of-a-fresh-clone-t933).
- Fixed: `Ctrl+Q` quits from the first launch's Welcome dialog (T932). Its plain-`q` close key ignored the Control modifier, so the first `Ctrl+Q` only closed the dialog. Now any `Ctrl` or `Alt` chord, a function key other than `F1`, and in Vi, Spacemacs and Helix the `:` command line (and Spacemacs's `SPC` leader) close the dialog (and What's New) and go on to the keymap, so each keymap's quit key (`Ctrl+Q`, Emacs's `C-x C-c`, `:q`, `SPC q q`, or `Alt+F` then **Quit**) works there as in the editor, unsaved-changes question included. The workspace-trust question also quits on a keymap's `Ctrl+Q` without recording an answer. Found by `scripts/bench-compare` (T900). [Welcome panel spec](crates/vix-welcome-panel/spec/index.md#keys-and-quitting-from-it-t932).
- Contributors: `scripts/bench-compare` (T900) launches the release `vix` and the other editors listed in `scripts/bench-compare.toml` (Helix, Neovim and, on macOS, Zed, whichever are installed) on the same project from the outside and records time to the first frame that shows the project, time to ready (the process tree quiet), CPU until ready, idle CPU, peak and final memory of every process the launch started and time to quit. Apps run interleaved in rotating order after warm-ups; every attempt, failed ones included, is kept with its reason in `runs.json` beside a `report.md` of median (min–max) and valid/attempted per metric with the machine, load, versions, project and cache state; an app whose instance is already running is refused, never killed. `scripts/test-bench-compare` drives fake apps (a crash, a timeout, a refusal) through it in the gate and on hosted CI without judging any time. First results, with their conditions, in [Performance](docs/performance/index.md#outside-in-comparison-t900-measured-2026-12-02).
- Contributors: `scripts/bench-editors` samples memory from the launch (T887): the whole process tree every 0.25 s and on every fork, exec and exit of one of its processes (kqueue on macOS, the child lists every 10 ms on Linux), reported as the peak and the settled figure, as RSS and, on macOS, as footprint (what Activity Monitor calls Memory; USS on Linux). Before, it sampled for 3 s after the first screen only, so a startup peak was missed for editors that run more than one process. `scripts/test-bench-editors` checks it on fixture children in the gate; the editor comparison and T830's targets are re-measured with the new columns in [Performance](docs/performance/index.md). [Test spec](spec/test/index.md#whole-app-budgets).
- Fixed: **LSP → Code Action** works with rust-analyzer, clangd and gopls. Vix now tells servers it takes code actions with their edits (rust-analyzer offered none without that, and clangd sent its fixes as commands only it can run), and it sends back the diagnostics as the server reported them, with their `code`, `source` and `data` (gopls found no fix for a rebuilt one). Found by the new language smoke. [LSP spec](crates/vix-lsp/spec/index.md).
- Added: the Test panel reads `go test -v`, CTest and Node's test runner (`--test-reporter=spec`) as well as cargo and pytest: their rows, failure locations, and **Rerun Selected Test** for one case (`go test -run '^Name$' PKG`, `ctest -R '^name$'`, `node --test --test-name-pattern`). [Test runner spec](crates/vix-test-runner/spec/index.md).
- Contributors: a language smoke with real tools (T902, T903). `scripts/language-smoke [--lsp|--debug] [LANGUAGE…]` drives the real App against the demo workspace's Rust, Python, Go, C and TypeScript apps (each new or extended with passing tests, a test that fails when `VIX_FIXTURE_FAIL` is set, a TODO, one intentional warning, tasks and a debug target): completion, hover, definition in the project and in a dependency, references, a quick fix, rename across files and format against the pinned servers, with a check that a broken UTF-16 column fails a case; then run, tests, Next Failed Test, Rerun Selected Test and a debug session (breakpoint, frames, a variable, evaluate, step over, run to the end) against the pinned adapters. Tools are pinned in `tui/tests/fixtures/language-tools.toml`, expected results live in each app's `smoke.toml`, and a missing tool is skipped with a line saying why. It never runs in `scripts/check` or CI. On the maintainer's Mac every case passes for Rust, Go and C servers and for Rust, C and Python debugging; Go and TypeScript cannot be debugged yet, as their adapters speak only TCP. [LSP spec](crates/vix-lsp/spec/index.md#real-server-smoke-t902), [DAP spec](crates/vix-dap/spec/index.md#real-adapter-smoke-t903).

- Added: surfaces whose data is still loading say so (T924). While the file index is still being walked (or was cut short), Search Everywhere and the `@@` workspace symbols show "Indexing files… N so far" as Quick Open already did, and Search in Workspace shows it in place of its key hint, until the walk lands and the search runs again. Workspace symbols from a language server say when that server is starting, busy with an indexing task ("is busy (Indexing)") or not running, on the prompt and in the result list, until it is ready (all 15 locales). New `vix_lsp::Lsp::readiness` and `Readiness`. [Workspace search spec](crates/vix-workspace-search/spec/index.md#readiness-t924), [Palette spec](crates/vix-palette/spec/index.md), [LSP spec](crates/vix-lsp/spec/index.md).
- Changed: one Esc closes every overlay and gives the focus back to the pane that had it (T925). Jump labels no longer move the focus to the editor until a label is typed, closing the notebook view leaves the focus where it was, and the database browser's history and saved-query lists, opened from the editor with no connection, close on one Esc instead of leaving an empty workbench. A new sweep opens every overlay from the editor, the explorer and the bottom dock and checks it; the overlays where Esc deliberately does something else (the terminal, the containers panel's forms) are listed with their reasons. New `App::open_overlay_names` and `App::overlay_names`. [Accessibility spec](spec/accessibility/index.md#5-keyboard-reachability).
- Contributors: benchmark budgets that fail, and a benchmark baseline per machine (T886, T901, T929). `scripts/bench-editors` records the 1-minute load average of every launch and the commit in its `--json` run, and `scripts/bench-editors --check RUN.json` judges Vix's medians (time to first screen, memory of the process tree, idle CPU) against `scripts/bench-editors-budgets.json`, a budget and a noise margin per case and metric: over budget plus margin exits 1, and a time measured while the load was over the file's limit is "no result" (exit 3), neither a pass nor a fail; memory and idle CPU are judged at any load. `scripts/bench-budgets` reads `target/criterion/` after a `cargo bench` and reports the user-facing bench ids (`editor/keystroke`, `editor/open`, `workspace_search/first_result`, `palette/fuzzy`, `render/frame`, `core/render`, `palette/rank`, `greedy_wrap/words`) over their bound in `scripts/bench-budgets.json`, or regressed by more than 20 % and an absolute floor against the saved Criterion baseline `budget`. `scripts/bench-baseline record` keeps a run's estimates under a machine name in `bench-baselines/` (ignored by Git unless committed on purpose) and `compare` prints the change per bench, flagging those over a threshold, and never fails. Both budgets files belong to the maintainer and change only with a measurement in the [performance guide](docs/performance/index.md#budgets-t886-t901-t929); no timing check runs in `scripts/check` or CI, only the self-tests `scripts/test-bench-editors` and `scripts/test-bench-budgets` on planted numbers. The harness also answers No once to the workspace trust question in its throwaway home, which hid the file's twentieth line when rust-analyzer is installed. [Test spec](spec/test/index.md#whole-app-budgets).

- Security: the HTTP client no longer sends a `Cookie` header over plain `http://` unless you opt in, and then only to this machine (T930). Such a request is refused before anything is sent, and Messages says why and how to opt in (all 15 locales): set `allow_local_cookie = true` in a new `[http]` settings table, which allows `localhost`, `127.0.0.0/8` and `::1` and nothing else (not `.local` names or private addresses). HTTPS is unaffected, a `.http` file cannot turn it on, and importing a settings bundle keeps your current value. Library: `vix_http_client::plain_cookie_refusal`, `is_loopback_host`, `PlainCookiePolicy`, `PlainCookieRefusal`, `HttpError::PlainHttpCookie` and `send_response_with_policy`; the existing send functions refuse. [HTTP client spec](crates/vix-http-client/spec/index.md#cookies-over-plain-http-t930), [HTTP client guide](docs/http-client/index.md#cookies-over-plain-http).
- Security: a public repository holds no private identifiers (T931). New `scripts/identifier-scan` finds home paths, personal email addresses, default machine names, agent and per-user scratch paths and private-network addresses with generic rules, plus the entries of a private list kept outside the repository (`$VIX_PRIVATE_IDENTIFIERS` or `~/.config/vix-dev/private-identifiers`), and never prints what it matched. `scripts/check` runs it first at every tier, `scripts/ci check` on every forge, the pre-commit hook on staged files and the pre-push hook on the commits a push adds; agents run it before each commit. Exceptions live in `scripts/identifier-patterns` with their reasons. Two sample addresses at real domains in the tree became `example` addresses. [Spec](spec/private-identifiers/index.md).

- Added: an always-on stall record (T921). When a key, click or paste takes longer than the new `stall_threshold_ms` setting (default 500 ms, `0` off) to reach the screen, Vix appends one line (UTC time, the slowest phase, the action id or key, the milliseconds) to `stalls.log` in its state directory (`~/.local/state/vix/`): owner-only, capped at 256 KiB plus one older file, never sent anywhere. The first stall of a session names the log in Messages (all 15 locales), and the privacy statement says so. It needs no `VIX_PROFILE` and costs about 39 ns per input when nothing stalls (`render_ops` `stall/quiet_frame`), about 0.02% of a frame. [Performance](docs/performance/index.md#the-stall-record-t921), [Terminal shell spec](tui/spec/index.md).
- Contributors: one inventory of the blocking work on the input thread (T922), in [`spec/test`](spec/test/index.md#blocking-work-on-the-input-thread-t922): each known call (Git for agent worktrees and the Git menu, agent conversation saves, `$aadToken`, `diff_marks`, small hot-exit backups, file reads and writes in the App) with its worst measured time and why it stays. The new `tui/tests/blocking_calls.rs` reads the table and fails when a listed call disappears or the App gains a `Command::output`, `fs::read` or `fs::write` without a row; the specs' "UI thread" notes link it. `vix_fileops::state_dir` is new.

- Contributors: every test a spec names must exist (T920). `tui/tests/spec_test_names.rs` reads every spec page and fails when a backticked `module::test_name` (a file under a `tests/` directory) or `<path>/tests/….rs::test_name` names no `#[test]` function; spans of that shape that are not tests are listed with a reason, and a requirement with no test says `Untested:` on its own line, counted in [Quality Metrics](docs/reference/quality-metrics.md). It shares its readers with the acceptance-table check. [Test spec](spec/test/index.md#every-test-a-spec-names-exists-t920).
- Contributors: `scripts/check-docs` checks code citations (T894): a code span `<path>.rs::<symbol>` fails when the file is gone or no longer defines the symbol, and a citation of Vix code by line number (`tui/src/app.rs:2519`) fails, with a self-test on a planted renamed symbol. `AGENTS.md` and `agents/workflow.md` say to cite symbols, not lines; the keybindings spec's audit is converted.
- Docs: a [VS Code migration ledger](spec/vscode-migration/index.md) (T890): each VS Code default key by command, each `tasks.json` and `launch.json` field the import reads, the settings a VS Code user changes first and every finding of Run Z's VS Code audit, with a status (same, different key, left out by decision, missing) and, for "same", the test that proves it. A test fails on an unknown status, a missing test, command or setting, or an unlisted VS Code keymap binding; the [VS Code guide](docs/vix-for-visual-studio-code-users/index.md) carries its generated summary.
- Contributors: the IntelliJ and VS Code keymaps are checked against the editors' own default keys (T904): [a table](crates/vix-keymap-model/spec/upstream/index.md) of IntelliJ actions and keys at intellij-community `dbf3592016dc`, and the ledger's key rows against VS Code 1.144.0's default keybindings in `keymaps/`. `tui/tests/keymap_upstream.rs` fails when a listed Vix binding changes or a deviation has no reason; the [IntelliJ guide](docs/vix-for-intellij-users/index.md) names the upstream version checked.

- Contributors: a study of [VSRustium](https://github.com/rokartur/vsrustium) (VS Code rebuilt in Rust on GPUI by AI agents) in the new [`spec/lessons`](spec/lessons/index.md): what it does well, what Vix should adopt (ranked) and not copy, risks, and an honest comparison. Run AA in `tasks.md` (T886–T895) adopts it: benchmark budgets that fail, memory peaks sampled from launch, a generated run status, a VS Code migration ledger, a network-silence check, GUI benchmarks, an idle-redraw guard, checked symbol citations and agent cost accounting. Done now: `agents/workflow.md` "Briefing a worktree agent" gives every worktree agent the same contract (T889), and `spec/test` describes the planned whole-app budgets. [Lessons](spec/lessons/vsrustium/index.md).

- Added: **View → Accessibility** sets the accessibility settings without editing `config.toml`: **Screen Reader Mode** (a check item, `view.screen_reader_toggle`), **Terminal Cursor ▸ Follow / Steady / Hidden** (radio items, `view.terminal_cursor_follow` / `_steady` / `_hidden`) and **High Contrast Theme** (`view.theme_high_contrast`, which says to use View → Theme to switch back). Each applies at once (leaving Steady gives back the terminal's own cursor shape), is confirmed on the status line in all 15 locales, is saved with the other settings on exit, and is in the command palette as "View › Accessibility › …". Menu items for a setting now show its state: `[x]`/`[ ]` for a check item, `(•)`/`( )` for a radio item (`vix_menu::Mark`, `Item::mark`). [Accessibility spec](spec/accessibility/index.md), [Menu spec](crates/vix-menu/spec/index.md), [Accessibility guide](docs/accessibility/index.md).
- Changed: `F5` (Debug: Start or Continue) and `Shift+F5` (Stop) now work in every keymap, not just the two VS Code ones: Apple, Emacs, Vi, Spacemacs, Eclipse, Sublime, Zed, Fresh, ttt and Helix gain them, and none of those keymaps had either key bound before. The IntelliJ keymaps follow JetBrains instead: `Shift+F9` starts or continues, `F9` resumes a paused session (**Run → Continue**) and `Ctrl+F2` (`Cmd+F2` on macOS) stops. New `vix_keybindings::lookup_function_key` looks a function key up in a keymap's own table (Spacemacs reads Vi's). [Keybindings spec](crates/vix-keybindings/spec/index.md), [Debugger guide](docs/debugger/index.md).
- Contributors: a study of JetBrains' IntelliJ Community source, read as data ([`spec/lessons/intellij`](spec/lessons/intellij/index.md), with a new [`spec/lessons`](spec/lessons/index.md) index): what the platform does well, what Vix should adopt and what it should not copy, the licensing and trademark risks, and an honest comparison. New tasks T920–T929 in `tasks.md` (spec-to-test links checked, an always-on stall record, an inventory of blocking work on the input thread, one edit-plan type, readiness notices, one Esc per overlay, an IntelliJ keymap ledger, agent guide budgets, signal-based end-to-end waits, a benchmark baseline), a `plan.md` section, and links from the spec index, `spec/comparisons` and `spec/ide-parity`.

- Fixed: opening an image or a PDF from the command line (`vix diagram.png`, `vix paper.pdf`) could leave the terminal in cooked mode: every key echoed (`^P`) and none reached Vix. The terminal graphics probe ran before the terminal was in raw mode, and its query thread put that mode back when it finished, which happens late in a terminal that is slow to answer (or tmux with no outer terminal). The terminal is now set up before anything opens. [PDF spec](crates/vix-editor/spec/pdf/index.md).
- Fixed: a PDF tab keeps its `Page 1/2 · 100%` segment on a crowded status bar, and the opening, opened and image messages, the size-limit confirmation and the Large File Viewer's title name the file by its workspace-relative path: the absolute path pushed the page segment off the bar and filled the title at 80 columns. [PDF spec](crates/vix-editor/spec/pdf/index.md), [Large File Viewer spec](crates/vix-large-file/spec/index.md).
- Fixed: the notebook view leaves the status bar visible, so what its keys report is seen (`x` on a Markdown cell, or "jupyter is not included in this build", which went only to the hidden Messages dock), and its key hint wraps instead of losing its last keys (Merge, Clear, Save, Close); the Large File Viewer's hint wraps at 80 columns too. Editing a cell in its own tab no longer leaves a crash backup behind once the text is written back, which came back after a restart as a stray untitled buffer. [Jupyter spec](spec/jupyter/index.md).
- Fixed: a debug adapter that cannot start says which command it tried and asks whether it is installed and on `PATH` (all 15 locales), instead of only "Failed to start debug adapter"; a `.vix/run.toml` that does not parse (say `adapter_id` where `[[debug]]` wants `adapter`) is reported on the status line as well as in Messages, so **Run → Debug Target…** no longer seems to do nothing. [DAP spec](crates/vix-dap/spec/index.md), [Tasks spec](crates/vix-tasks/spec/index.md).
- Fixed: after **Comment on Review Line…** the status line shows the new comment count (it kept the count from when the review opened), and review, HL7 reply, test output and PDF tabs get no git change gutter (every line was marked as added in a repository). [Review spec](crates/vix-review/spec/index.md), [Git spec](crates/vix-git/spec/index.md).
- Fixed: the command palette lists **FHIR Bundle…** and **Clear Last FHIR Bundle** once; their pre-T811 alias ids showed as second copies (and so did the LSP selection-range aliases). In screen-reader mode a warning that is also put on the status line is no longer listed twice in Messages. [Palette spec](crates/vix-palette/spec/index.md), [Accessibility spec](spec/accessibility/index.md).

- Contributors: research notes on OpenIDEA, an IntelliJ-style IDE in Rust and Tauri, in [`spec/lessons/openidea`](spec/lessons/openidea/index.md) (new [`spec/lessons`](spec/lessons/index.md) index): what it does well, what Vix should adopt and not copy, risks (trademark, agent-written volume, parity claims) and an honest comparison. The adopted lessons are new tasks T900–T907 (an outside-in benchmark against other editors, Criterion budgets, real-server language smoke with pinned versions, language fixtures with run and debug smoke, keymap parity against upstream keymaps, an IDE parity ledger, evidence by kind of change, language server alternatives and additions), with a plan section and planned-work notes in the test and IDE parity specs.

- Contributors: the demo GIFs are re-rendered with real [VHS](https://github.com/charmbracelet/vhs), and every demo now also has an asciicast (`docs/demos/<name>.cast`) for the website's asciinema player. `scripts/render-demos.sh --container --casts` does it all in containers, installing nothing on the host: it builds a Linux `vix` in the rust image `scripts/check-linux` uses (same cargo volumes), then runs VHS from `ghcr.io/charmbracelet/vhs` with clangd, git, pexpect and pyte added, and records each cast with `scripts/vhs_lite.py`. Each tape now runs in its own fresh copy of the demo workspace, committed in a scratch git repository on branch `main` (`VIX_DEMO_WORKSPACE`), so the status bar shows `main` instead of whatever branch the checkout is on, and no tape can change the committed fixture; `scripts/render-demos-lite.sh` does the same. The tapes set a Nerd Font, so Vix's icons draw instead of empty boxes, and use the palette where they pressed a key VHS cannot send (F1, F12, End, Alt+Left, Shift+Down). `db-workbench.tape` runs its query with Ctrl+Enter, which VHS's terminal sends as a plain Enter, so it is marked `# Render: lite` and its GIF is drawn from the `vhs_lite.py` recording. `ai-agents.gif` is not re-rendered (it drives the real Claude Code and Codex).

- Fixed: a database keyring helper (Linux `secret-tool store`) that exits without reading the password is waited for, so it no longer lingers as a zombie process until Vix exits, and the password counts as not saved even if the helper exited successfully. [DB spec](crates/vix-db/spec/index.md).

- Fixed: a native coding agent (Codex, Claude Code) or ACP agent that stops reading and exits mid-turn is reported with its own words: its last reply or failure and its stderr, as "the agent exited" ends a turn. Depending on timing, Vix sometimes reported "Broken pipe" instead, from answering a message just before the agent left, and an ACP agent's last messages could be dropped. A write that meets a closed pipe now waits for the agent's output to end. [ACP spec](crates/vix-acp/spec/index.md), [providers spec](spec/ai-agents/providers.md).

- Docs: recorded demos for Find, the language-server features, the command palette, hunk staging and the database workbench (T835). New `docs/demos/find.gif` (find in the buffer, Find Next after the box has closed, replace every match, Search in Workspace) and `docs/demos/lsp.gif` (clangd on a new small C file in the demo workspace, `c-app/wordcount.c`: hover, go to definition and back, a mistake typed and shown in **Diagnostics…**); `palette.gif`, `git-hunks.gif` (now commits the first hunk alone, so the second is visibly still a change) and `db-workbench.gif` are re-recorded. Each is at the top of its guide ([Find](docs/find/index.md), [LSP](docs/language-server-protocol/index.md), [Command palette](docs/command-palette/index.md), [Hunk staging](docs/git-hunks-and-conflicts/index.md), [DB](docs/db/index.md)), and Find and LSP join the README's demo table. Every tape now waits for the first-run Welcome screen instead of a fixed pause, runs Vix with a fresh `HOME` and XDG directories, and turns language servers off unless it is the LSP tape, so the servers a machine has installed cannot open a trust question in the middle; the git tape makes its throwaway repository under that fresh directory. `scripts/render-demos.sh` and `scripts/render-demos-lite.sh` skip a tape whose `# Requires:` program is not on `PATH` (the LSP tape needs `clangd`). `scripts/vhs_lite.py` decodes the terminal's output as one stream (a character split between two reads became a stray glyph in the GIF) and knows `F2`, `F12`, `Home`, `End`, `Alt+Left` and `Alt+Right`.

- Fixed: accepting a line (`:`) or a symbol (`@`) in the command palette now clears the selection (T835). After a find, the match stayed selected when you jumped elsewhere with `:24`, so the next key you typed replaced that match, lines away from the cursor. [Palette spec](crates/vix-palette/spec/index.md).

- Fixed: the command palette's `@` symbol preview is titled with the file's workspace-relative path, like a file preview, and Back/Forward (`Alt+Left`/`Alt+Right`) report `path:line` relative to the workspace; both showed the absolute path (T835).

- Fixed: a remote-agent command that exits at once (not an agent, or one that failed to start) is reported as "the remote agent did not say hello" every time; depending on timing it was sometimes reported as a broken pipe instead. This also made a `vix-authority` test fail now and then on Linux CI.

- Contributors: the `alpine-sshd` CI job (T801) installs the musl target for the toolchain `rust-toolchain.toml` pins; it added it only to `stable`, so every run failed with "can't find crate for `core`".

- Faster: a trusted workspace no longer looks up every built-in language server before its first screen (T830). Startup used to search `PATH` for all twelve built-in programs (rust-analyzer, gopls, pyright, clangd and the rest), about 100 ms on a machine with a long `PATH`, in every trusted workspace, even an empty one. Now each language's server is looked up when the first file of that language opens, once, so **View → LSP Status** lists a built-in server after a file of its language has opened. Library: `vix_lsp::defaults::for_extension`, `Builtin::handles`, `Builtin::resolve`. [LSP spec](crates/vix-lsp/spec/index.md#built-in-servers), [performance notes](docs/performance/index.md#startup-and-memory-targets-end-to-end-t830-measured-2026-12-01).

- Added: `nerdctl://` workspaces (T718c). A running containerd container now opens as a workspace through `nerdctl exec`, like `docker://` and `podman://`: `vix nerdctl://web/srv/app`, **File → Open Remote…**, and `w` on a running container in **OC → Open Workspace in Container…** when the OC engine is nerdctl (it used to refuse with a message). Environment values for tasks and servers go to nerdctl by name (`-e NAME`), never on the command line. `nerdctl exec` exits 1 whenever the command inside fails, whatever its status, and names the real status on its last error line; Vix reads it back from there, so "not found", "already exists" and the check that a file did not change on disk before a save work as with Docker (without it, saves could not tell a conflict from another failure). A task or server that fails inside a nerdctl container still reports status 1, since nerdctl does not pass its status on. Dev containers and containers on an SSH host stay Docker and Podman. Checked against nerdctl 2.3.1 on containerd 2.3.1; `VIX_TEST_NERDCTL` runs the conformance suite against a real container (all 15 locales). Library: `vix_authority::container::ExecKind::Nerdctl`, `ssh::Transport::script_status`. [Container spec](crates/vix-authority/spec/container/index.md#nerdctl-t718c), [remote editing guide](docs/remote-editing/index.md#containers).

- Contributors: coverage of the five core crates checked (T831, seventh slice). Measured per crate with `cargo llvm-cov -p <crate>`, each was already over the 90% line-coverage target: `vix-editor-core` 99.3%, `vix-fileops` 97.9–98.3%, `vix-git` 97.3% (now 98.6%), `vix-lsp` 99.4%, `vix-db` 99.45% (now 99.5%). New tests cover `vix_git::status_in` for a subdirectory workspace and a named directory, `workspace_prefix`, `repo_toplevel` and `is_partial_clone` against a throwaway repository, and the DB workbench's query history and saved queries round-tripping through the isolated config directory with owner-only permissions. No bugs found. [Test spec](spec/test/index.md).

- Security: an ACP agent's proposed edit is now saved through a writer that cannot be raced out of the workspace (T832). Since T857 the save re-checked the path just before writing, but the check and the write were still two separate looks at the path, so an agent with its own write access could swap the file, or a folder on its way, for a symlink in the moment between them. The save now walks from the workspace root to the file's folder one step at a time, holding each folder open and refusing any symlink it meets (`O_NOFOLLOW`), refuses a symlink that now sits at the file's name, and puts the new file in place with a rename inside that held folder, which never follows a link. Copying a folder over SSH without the remote agent already replaces the symlinks inside an existing destination tree (T857); that is unchanged.

- Fixed: git commands that read their input from Vix (staging edited content, applying a hunk patch) report git's own error when git exits before reading it, for example outside a repository; Vix used to report a "broken pipe" instead. This also made a `vix-git` test fail now and then on Linux CI.

- Docs: the [IM guide](docs/im/index.md) opens with a recorded demo, `docs/demos/im-share.gif`: share a selection in Notes, then press Enter on its `path:line` reference to jump back (T757). Its tape, `docs/demos/im-share.tape`, now waits for the first-run Welcome screen and skips a workspace-trust question instead of sending keys into them. Guides now name only menu items that exist: **Search in Workspace → Dock** is a command-palette action (`search.workspace_dock`), not an Edit → Find item, as [Find and replace](docs/find/index.md) and [Bottom dock](docs/bottom-dock/index.md) said; the bottom dock's toggle is **View → Layout → Show/Hide Bottom Dock**, and the dock is shown by default. [Your first session](docs/tutorials/01-your-first-session/index.md) had four more wrong menu labels and sent `Ctrl+Shift+F` results to the dock (they open the search panel). `tui/tests/cookbook.rs` now also checks the bold menu paths of those two guides, the IM guide and that tutorial against the menus. [Test spec](spec/test/index.md#the-cookbooks-recipes-are-real-t828).

- Fixed: on macOS a terminal tab now opens even when the system briefly refuses a pseudo-terminal (T885). While other programs were opening terminals, `openpty` sometimes failed with "Unknown error: -6" (an internal macOS code that should never reach a program) and the tab did not open, though trying again a moment later worked. Vix now tries up to five times, pausing 25 to 200 ms between tries, and if every try fails the error says "could not open a pseudo-terminal (tried 5 times)" with the cause. This covers every terminal tab, its restart, the OC menu's container shell and a remote workspace's SSH session. Under twelve parallel copies of the `vix-terminal` tests at a load of 35 to 85, 6 runs in 120 failed this way before and none in 1440 after. [Terminal spec](crates/vix-terminal/spec/index.md).

- Fixed: shutting down a Jupyter kernel that Vix connected to but did not start now reliably sends it the shutdown request (T885). Vix waits up to two seconds for the kernel's answer before it closes the connection, but it took any shutdown answer, including the one to an earlier **Restart Kernel** that it had not read yet; it then closed the connection at once, sometimes before the shutdown request had gone out, so the kernel kept running. Only the answer to this shutdown request ends the wait now. A new test sends a restart and a shutdown back to back to a kernel that answers the shutdown late; it failed every run before the fix. [Jupyter spec](crates/vix-jupyter/spec/index.md).

- Contributors: the `vix-jupyter` `launched_kernel.rs` tests and one more `vix-terminal` test are deterministic (T885). The Jupyter tests launched their stand-in kernels on loopback TCP, where Vix picks five free ports and releases them for the kernel; another socket took one first in 3 runs of 300, the fake kernel's bind failed with `AddrInUse` and the test timed out. They now use IPC, Vix's transport on Unix (the restart tests bind a new fake after the relaunch, as a real kernel binds its sockets afresh). What was left, `restarting_a_kernel_vix_did_not_launch_asks_it_to_restart` failing 7 runs in 2400, was the shutdown bug above; with both fixed, none in 2400 runs of that test and none in 480 of the whole file, sixteen copies at a time at a load of 50. A wait on the fake kernel now reports the kernel's events when it times out. And `typed_text_reaches_the_shell_and_echoes` saw `cat`'s late copy of a pasted line land between two echoed keys (2 in 480); it now waits for both copies before typing (none in 480 after). [Test spec](spec/test/index.md#flaky-tests).

- Tests: test-impact analysis (T831, sixth slice). `scripts/test-impact` names the workspace crates whose tests a change can affect: the crates with files changed since the merge base with `main` (or `--base REF`), plus every crate that depends on one of them through a normal, build or dev dependency. It prints `-p` flags, crate names or a Markdown report giving each crate and why it is there; a root manifest, lockfile, toolchain, lint or `.cargo/` change, or nothing to compare with, means the whole workspace. `scripts/check --tier fast` now runs the tests of the changed crates' dependents too, not only of the changed crates (clippy still covers only the changed crates), so a change that breaks a dependent's tests fails the edit-loop tier and the pre-push hook instead of the full gate; `--scope changed` uses the same closure as before. A GitHub pull request's run summary now shows the report (`scripts/ci test-impact`, advisory). [Test spec](spec/test/index.md#test-impact).

- Added: reopen a remote SSH workspace in its dev container (T798). In an `ssh://` workspace, **OC → Reopen in Dev Container** now runs `devcontainer up` **on the host**, in the project's folder there (the container's engine and its bind-mounted files are the host's), and then works inside that host's container through the same SSH connection, the VS Code Remote-SSH plus Dev Containers combination. Vix first checks that the host has the `devcontainer` CLI and Docker or Podman and, if not, says what to install there; it asks before building, as locally, and the workspace that results is trusted. The status bar names both hops (`⇄ me@box → docker:dev@3f9c…`), and trust and the session are kept per host, container and folder. A dropped SSH connection and a stopped container are now told apart: each has its own warning, and **File → Reconnect Remote** reconnects only SSH after the first (never touching the container, which kept running) and starts the same container again (no rebuild) after the second, in a trusted workspace. The workspace's name, `ssh+docker://user@host/[user@]container/path` (or `ssh+podman://`), also opens directly from the command line or **File → Open Remote…**. Tasks, git, search, language servers, the debugger, the terminal and the remote agent all run inside the container (all 15 locales). Library: `vix_authority::container::SshContainerTarget`, `SshExecTransport`, `SshContainerAuthority`, `remote::RemoteTarget::SshContainer`, `ConnectOptions::start_container`, `LostHop`, `ConnectionLost` (every lost connection now says which hop), `Transport::lost_hop`. Tests run the fake engine behind the fake `ssh`, so the whole path runs with no network; `VIX_TEST_SSH_DOCKER` runs the conformance suite on a real host with Docker. [Container spec](crates/vix-authority/spec/container/index.md#containers-on-an-ssh-host-t798), [remote editing spec](spec/remote-editing/index.md#dev-containers-on-an-ssh-host-t798), [remote editing guide](docs/remote-editing/index.md#dev-containers-on-an-ssh-host).

- Docs: the [Cookbook](docs/cookbook.md) is rewritten and checked (T828, fourth slice). The old page gave keys that do something else in the default keymap (`Ctrl+G` is Find Next, not Go to Line; `Ctrl+Shift+O` is Open Recent, not Go to Symbol), a `[format]` table no setting reads, and a Git panel that expands files into hunks, which it does not. It now has 87 recipes (the old page had 44), more than 40 of them on jobs it did not cover (bookmarks, jump labels, recent locations, surround, align, case conversion, pipe through a command, paste from history, undo tree, local history, Edit Directory, file compare, the Large File Viewer, branch review, interactive rebase, blame, stash, structural replace, editing search results in place, the Todo Tree, tasks, the terminal, the debugger, schema compare, HTTP requests, Org capture, agenda and Roam, per-project settings, a Rhai command, SSH and containers, AI), each naming the menu path, its action id and, where one exists, the default key. The page is now in the book. New `tui/tests/cookbook.rs` checks every menu path against the menus, every key against the generated keymap references and every action id against the action reference, so a renamed item or a moved key fails the gate. [Test spec](spec/test/index.md#the-cookbooks-recipes-are-real-t828).

- Added: Jupyter notebooks (T804). Opening an `.ipynb` shows its cells instead of JSON: code, Markdown and raw cells, each code cell with its saved outputs beneath it (text, streams and errors with ANSI colors removed; PNG and JPEG through the image tab with `o`). Edit a cell in a tab of its own (**Save** puts it back), add, delete, move, split and merge cells, change a cell's type, clear outputs, undo and redo; with the `jupyter` feature, run a cell or every cell on the workspace kernel (the same launch, trust question and status segment as **Run**), with the execution count and outputs updated in place. Saving never damages a notebook: nothing edited saves byte for byte, and otherwise every untouched cell, the metadata (widget state included) and every field Vix does not know keep their bytes while edited cells are written exactly as Jupyter's `nbformat` writes them, in the file's own indentation, so a diff shows only the change; a notebook is never reformatted or whitespace-trimmed on save. nbformat 4.0 to 4.5 is supported (cell ids from 4.5); other versions stay open as JSON with a message. **Edit → Mode → Notebook…** (`tools.edit_notebook`) shows the view again; `v` shows the notebook as plain text, and the new `vix --notebook-text PATH` prints it for a git `textconv` driver. All 15 locales. Library: `vix_jupyter_core::notebook`. A new `notebook` fuzz target and a corpus of notebooks written by nbformat test the round trip. [Jupyter spec](spec/jupyter/index.md#notebooks-t804), [Jupyter guide](docs/jupyter/index.md#notebooks), [CLI](docs/cli/index.md#git-diff-for-notebooks).
- Added: PDF preview (T803). Opening a `.pdf` now shows it in a read-only PDF tab instead of refusing a binary file: one page at a time, drawn through the same terminal image path as images (kitty, iTerm2, Sixel or half blocks), fit to the view's width. `PageDown`/`PageUp` or `n`/`p` change page, `Home`/`End` go to the first and last, `g` asks for a page, `+`/`-` zoom (50–400 %), `0` fits the width again, the arrows scroll a zoomed page, and the status bar shows `Page 2/14 · 100%`. `t` shows the extracted text in the tab's read-only buffer (each page marked) for search and copy, `/` opens the find bar in it, and `Esc` returns to the page. Pages are rendered by Poppler's `pdfinfo`, `pdftoppm` and `pdftotext` when they are installed (nothing is linked into `vix`; the spec records why over a pure-Rust renderer, PDFium or MuPDF); without them Vix shows how to install Poppler and opens nothing. A password-protected or damaged file says so and opens nothing. Every tool runs on a worker, never in the draw, killed after 20 s; files over 64 MiB and page bitmaps over 40 megapixels are refused. A remote workspace's PDF is read through the authority with that cap and rendered locally (all 15 locales). [PDF spec](crates/vix-editor/spec/pdf/index.md).

- Changed: a minimal build inspects FHIR Bundles offline (T811). **Tools → FHIR Bundle…** and **Tools → Clear Last FHIR Bundle** read only what is already in the editor, so they are now in every build, including one compiled without the `http` capability: open a Bundle saved as a file and browse its entries like HL7 View. Their action ids are now `tools.fhir_bundle` and `tools.fhir_clear`; keybindings and scripts that name the old `tools.http_fhir_bundle` and `tools.http_fhir_clear` keep working in every build. Sending a request still needs `http`, and so does following a Bundle's `next` page: without it, `n` in the viewer says the capability is missing and the viewer's key hint leaves it out (all 15 locales). [FHIR spec](crates/vix-fhir/spec/index.md#offline-inspection-t811), [FHIR guide](docs/fhir-client/index.md#offline-bundles), [Cargo features spec](spec/cargo-features/index.md).

- Fixed: FHIR results now stay in memory until you save them, across the whole editor (T805). A reply opened in an unsaved tab, and so did every entry opened from the Bundle viewer and every error view, and crash recovery (hot exit) backed those tabs up to disk and offered them back on the next start. Every tab a FHIR reply opens, and every entry opened from it, is now memory-only: it is never backed up, so a crash or a quit leaves no copy and nothing is offered back, while your ordinary unsaved files are still recovered. Save As (after which the tab is an ordinary file) and Edit → Copy / Cut are the deliberate exports; a Vi or Helix yank or delete in a result tab stays inside Vix instead of reaching the system clipboard, ghost-text completion never sends a result to an AI provider on its own, and Cowork cannot share one. New **Tools → Clear Last FHIR Bundle** forgets the last response, its rows and the versions seen, and Vix does the same when you open another workspace or send to a different server (all 15 locales). A headless acceptance test opens synthetic results carrying a unique marker beside an ordinary draft, runs an idle pass, a crash and restart, and a quit and restart against isolated storage, and requires no stored file, recovery prompt or screen to hold the marker while the draft is recovered. Library: `vix_editor::editor::Retention`, `Tab::retention`, `Tab::is_memory_only`, `Editor::new_memory_only_tab`. [FHIR spec](crates/vix-fhir/spec/index.md#result-lifetime-t805), [FHIR guide](docs/fhir-client/index.md#privacy), [hot exit spec](crates/vix-undo-store/spec/hot-exit/index.md), [`SECURITY.md`](SECURITY.md#sensitive-results).

- Fixed: on macOS a terminal tab no longer loses the last output of a command that prints and exits at once (T884). When the child's exit closed the last copy of the terminal device before Vix had read its line (`printenv`, `echo`, a failing `ssh`, a short OC `exec`), the line was gone: about 3 such commands in 100 on a loaded Mac. Vix now keeps its own copy of the terminal device open until the child has exited, so everything it wrote is read, and the tab is marked exited only after its last output is on screen. This covers every terminal tab, the OC menu's container shell and a remote workspace's SSH session. Under `scripts/flaky-hunt` the new test lost 25 lines in 10 runs before the fix and none in 30 after. [Terminal spec](crates/vix-terminal/spec/index.md).

- Contributors: two more tests that failed only now and then are deterministic (T884). The Jupyter test `interrupt_by_signal_reaches_the_launched_process` timed out with no event when its SIGINT arrived while the stand-in kernel script was still waiting for the `mv` that published its connection file, before it had set its `trap`: `sh` ignores a SIGINT that its foreground child does not die of, so the script never exited. The trap is now set before the file is published (a 1 s pause after publishing failed 3 runs in 3 before, passes 3 in 3 after). And `tui/tests/action_catalog.rs` read `vix_menu::menus()`, which a test that builds an `App` filters by the build's capabilities, so in a default build `ai.agent_conversations` lost its menu leaf whenever such a test ran first; it now reads the new, never filtered `vix_menu::all_menus()` (a test that sets the filter first failed before and passes now). [Test spec](spec/test/index.md#flaky-tests), [Menu spec](crates/vix-menu/spec/index.md).

- Fixed: `scripts/verify-release` accepts an ordinary download (T813). Checked against real downloads of 3.1.0, it refused one archive with the release's `sha256.sum`, because that file lists every asset of the release. A file that only a whole-release manifest (`sha256.sum`, `linux-packages.sha256`, `SHA256SUMS`) lists and that you did not download is now reported as `not downloaded` and skipped; a file missing beside its own `<file>.sha256` still fails, as does a directory in which nothing verifies, and the new `--complete` requires a whole release. [Verifying a download](docs/verify-release/index.md) now has one table by distribution route naming the artifact, signer, trust source, command and what a real download of it gave on 2026-12-02. That check found gaps, now stated on the page and in `SECURITY.md`: the installer scripts and the SBOM are covered by no checksum (the shell installer does check the archive it downloads), the minimal build has not been on a release since 2.0.2, 3.1.0 has no desktop-GUI SBOMs, and npm 3.1.0 has no provenance attestation. [Packaging spec](spec/packaging/index.md#verifying-a-download).
- Tests: App acceptance tests (T813). [`spec/acceptance`](spec/acceptance/index.md) lists each cross-feature promise (where the App joins two features: a tab one makes for another, one action reached by several routes, work kept across a restart) with one named test, linked from both owning specs. New in `tui/tests/integration/acceptance.rs`: Find from the menu bar, the palette and its key is one action; a workspace search hit and a task problem land in the tab that already holds the file with unsaved edits; after a crash the restored session reopens every tab and offers the dirty file's backup. Four existing end-to-end tests are named for the interrupted save, the previewed LSP edit, the test panel and the FHIR Bundle viewer. `tui/tests/acceptance_links.rs` fails when the table, the tests and the specs' links disagree. [Test spec](spec/test/index.md).
- Added: FHIR writes say where they go and whether they happened (T807). **Create**, **update** and **delete** now show the operation and the server's base URL and wait for `y` before sending. Vix keeps the `ETag` a server returns (shown as the resource's version on the status line) and sends `If-Match` on an update, from the buffer's `meta.versionId` or the last read of the same resource, so a server that supports version-aware updates refuses a stale one; that refusal (`412`/`409`) is a visible conflict on the status line and in Messages, and the edited buffer is left as it was. A write that was rejected locally or never connected says it was **not sent**; one that was sent but got no reply says its **outcome is unknown** (read the resource before retrying). While an exchange is in flight the status line names it and its server, and a second Enter is refused instead of sending the write twice (all 15 locales). Library: `vix_fhir::etag`, `body_version`, `is_version_conflict`, `BuiltRequest::with_if_match` / `if_match`, `Spec::target`, `Interaction::word` / `is_write`, `FhirError::OutcomeUnknown`, `net::execute_capped_with`; `vix_http_client::HttpError::NotConnected` and `HttpError::not_sent` (a refused connection is now `NotConnected` rather than `Transport`). [FHIR spec](crates/vix-fhir/spec/index.md#writes-destination-version-conflicts-t807), [FHIR guide](docs/fhir-client/index.md), [HTTP client spec](crates/vix-http-client/spec/index.md).

- Added: HL7 Send over TLS (T810). Type the target as `mllps://host:port` and the message goes inside TLS 1.2/1.3: the server's certificate is verified for the host you typed, against the bundled web roots or a pilot's private CA (`tls_ca_file` in a new `[hl7]` settings table), with an optional client certificate for mutual TLS (`tls_client_cert`, `tls_client_key`) and an optional SHA-256 pin on the server certificate (`tls_pin_sha256`). Every check completes before the message is written, so an untrusted, misnamed or unpinned server never receives it, and the failure says which check failed. `require_tls = true` refuses plaintext to anything but loopback, where a managed tunnel's local end listens. The reply tab now has transport lines: plaintext, or the TLS version, cipher suite, server certificate fingerprint and how the peer was identified. The HL7 guide has a new "Transport security for pilots" section on choosing the route (native TLS or a managed tunnel) and pinning the peer. A settings bundle cannot change the `[hl7]` table silently.

- Contributors: two tests that failed once each under load are fixed rather than retried. The fake ACP agent's kill and release scripts waited a fixed 0.5 s before acting, which a slowly starting Python outlived; they now wait for the command's first output. `vix_acp::Terminal::try_exit` (and so `terminal/wait_for_exit`) now reports an exit only once the command's output has been read to the end, so `terminal/output` right after it holds every byte; a command that leaves a background process holding its output open is reported `DRAIN_GRACE` (5 s) after it ends. The `vix-terminal` project-environment test no longer depends on a child that prints and exits at once, whose line macOS can drop before it is read. Reproduced and checked with `scripts/flaky-hunt`. [Test spec](spec/test/index.md#flaky-tests), [ACP spec](crates/vix-acp/spec/index.md).

- Fixed: a FHIR **OperationOutcome** reply no longer mixes prose into its JSON (T806). The readable issue lines used to be prepended to the JSON in one tab, so the tab could not be passed to a JSON tool or saved as valid JSON. The JSON now opens alone in its own tab and the issue lines (`error (not-found): …`, `at <expression>`) in a plain-text tab beside it; the status line gives the HTTP status and the number of issues (all 15 locales). Tests now follow decimals (`2`, `2.0`, `2.00` and a fraction longer than a 64-bit float) and their units through the response tab, the screen, the Bundle drill-down and Save As. [FHIR spec](crates/vix-fhir/spec/index.md), [FHIR guide](docs/fhir-client/index.md).

- Changed: the FHIR profile's OAuth scheme is now called `oauth_client_secret` in `.vix/fhir.json` (T812). It was called `smart_backend`, but it sends a shared client secret with HTTP Basic (`client_secret_basic`), while SMART Backend Services 2.2 requires a signed JWT client assertion (`private_key_jwt`); the guide and spec now say which it is. `"type": "smart_backend"` is still read as the same scheme, so existing profiles work unchanged. SMART discovery and signed assertions are not implemented yet. [FHIR spec](crates/vix-fhir/spec/index.md#shared-secret-oauth-t812), [FHIR guide](docs/fhir-client/index.md).

- HL7 Send labels the acknowledgement's stages separately (T808). Under the summary line the reply tab now says whether `MSA-2` names the message sent (matches, missing, or names another message), then the **commit stage** and the **application stage** each on its own line, so a commit-only `CA` reads as "application stage: not reported" instead of looking like the message was processed, and an original-mode `AA` does not claim a separate commit. A reply with an empty `MSA-2` now says on the status line that it names no message instead of quoting an empty id (all 15 locales). Library: `vix_hl7::StageOutcome`, `Correlation`, `AckCode::commit_outcome`, `AckCode::application_outcome`, `Ack::correlation`. Tests cover matching, missing and differing `MSA-2`, every negative code and a silent peer timing out, over a loopback socket and through the App. [HL7 spec](crates/vix-hl7/spec/index.md), [HL7 guide](docs/hl7/index.md).

- Fixed: the FHIR Bundle viewer tells same-name records apart and shows names from everywhere as they are supplied (T815). A patient's name was the first name's `text` or else "family, given", one ordering imposed on every culture, and two people with the same name (or the same `Patient/id` from two servers) looked identical. Supplied name text is now preferred from any current name and shown as written (right-to-left and family-first names keep their order); a name given only as parts labels each part (`García (family), Lucía (given)`, `Sukarno (given)`). Each row adds the first identifier with its type label, and a detail area under the list shows the highlighted record's whole name, every identifier with its type and system (or "no system"), and its reference, status, `fullUrl` and `meta.source` together. Columns narrow with the terminal and are cut by screen width (all 15 locales). Library: `vix_fhir::Entry::context`, `EntryContext`, `PersonName`, `Identifier`. [FHIR spec](crates/vix-fhir/spec/index.md#names-identifiers-and-source-context-t815), [worldwide spec](spec/worldwide/index.md), [FHIR guide](docs/fhir-client/index.md).

- Remote SSH and containers on Alpine and other musl hosts can now use the remote agent (T801). With `remote_agent = "upload"`, a Linux machine this build cannot run on (musl, another architecture, or any Linux from a Mac or Windows) is sent the **statically linked musl build** of the same Vix version from your local agent store, `~/.local/share/vix/agents/<version>/<target>/vix` (`x86_64-unknown-linux-musl` or `aarch64-unknown-linux-musl`); a static musl Vix sends itself to any Linux of its architecture. The find step now detects the remote C library (`/etc/alpine-release`, `/lib/ld-musl-*`, `ldd`, `getconf`); the remote SHA-256 and `--version --json` checks still guard every upload, and with no usable binary the shell scripts are used and Messages names the missing file. Vix does not download the build yet: the agent spec records why a checksum published beside the asset is not enough and what the release needs first. The status bar now shows each remote host's mode, `⇄ host · agent` or `⇄ host · shell` (all 15 locales). Also checked: the shell scripts on BusyBox as an unprivileged user (its `stat %W` prints a literal `W`, read as no birth time). Contributors: `scripts/test-ssh-alpine` and a GitHub-only `alpine-sshd` job run the conformance suite over a real Alpine `sshd`, scripts then agent. Library: `vix_authority::ssh::agent_sources`, `RemotePlatform`, `LocalPlatform`, `AgentSource`, `Libc`, `SshOptions::static_agents`, `ExecOptions::static_agents`, `Authority::access_mode` / `AccessMode`. [Agent spec](crates/vix-authority/spec/agent/index.md#which-binary-is-sent-t801), [SSH spec](crates/vix-authority/spec/ssh/index.md#busybox-and-musl-hosts-t801).

- HL7 Send keeps names intact in legacy character sets (T809). The message is written in the set its `MSH-18` declares (`ASCII`, `UNICODE UTF-8`, `8859/1` or `8859/15`; UTF-8 when none is declared) instead of always UTF-8, and the reply is read in the set *it* declares instead of lossy UTF-8, so an accented name reaches an 8859/1 site as one byte per letter. An unsupported declaration, or a character the declared set cannot write, is refused before anything is sent with a status line naming the set (and the character's line and column, where the cursor moves). The reply tab names the set it was read in, counts undecodable bytes, and ends with the reply's original bytes as a hex dump; a reply in an unsupported set also warns in Messages (all 15 locales). Library: `vix_hl7::charset` (`Charset`, `Declared`, `encode_message`, `decode_message`, `hex_dump`), `mllp::normalize`; wire fixtures checked against a second, independent codec. [HL7 spec](crates/vix-hl7/spec/index.md), [HL7 guide](docs/hl7/index.md).

- Fixed: large and incomplete FHIR replies (T814). A reply over 10 MiB used to open as `<failed to read body: …>` with "FHIR response received", as if the exchange had finished; replies are now read up to 32 MiB, and one that is **too large** (nothing opens; narrow the search or page it with `_count`), **incomplete** (the connection dropped or the JSON stops early; what arrived opens as plain text) or **unreadable** (not JSON text) is its own result on the status line and in Messages, and never reaches the Bundle viewer. Large Bundles are read once and browsed as rows, each resource kept as text until its entry is opened: a 6.5 MiB Bundle reaches a usable viewer in about 0.1 s instead of 0.2 s and takes less than half the memory, and a 29 MiB one (45,000 results) in about 0.4 s. Home and End jump to the first and last row (all 15 locales). Library: `vix_fhir::parse_bundle_lazy`, `MAX_REPLY_BYTES`, `FhirError::Incomplete`, `net::execute_capped`; `vix_http_client::send_response_capped`, `BodyState`. [FHIR spec](crates/vix-fhir/spec/index.md), [HTTP client spec](crates/vix-http-client/spec/index.md), [performance guide](docs/performance/index.md).

- Fixed: in a partial clone (`git clone --filter=blob:none`) Git → Blame Line, File History, a commit's diff opened from the Git log, File History or the commit graph, and Open File at Revision… no longer freeze Vix while git fetches the blobs they need from the remote. Measured on a local filtering remote, blaming an old line made 297 separate fetches (44 s, longer against a real server) and the others one each; in a partial clone they now run in the background with a "Fetching from the partial clone's remote…" status and their result appears when it arrives (the action returns in about 14 ms). A full clone fetches nothing and works as before (all 15 locales). Library: `vix_git::is_partial_clone`, `parse_partial_clone`. [Git spec](crates/vix-git/spec/index.md#partial-clones-t800f), [Git monorepos](spec/git-monorepos/index.md#partial-clone-t800f).

- Faster start with a file: opening a file in a workspace you have not yet trusted or declined looked up all twelve built-in language servers on `PATH` to decide whether to ask about one, even for a `.txt` or `.log` that none serves; with a long `PATH` (123 entries here) that held the first screen back by about 90 ms. It now looks up only the servers for that file's extension: a 10,000-line Rust file shows in 61 ms instead of 206 ms and a 100 MB log in 82 ms instead of 367 ms on the same loaded machine. Contributors: `scripts/bench-editors --targets` measures Vix against T830's startup and memory targets (an empty workspace in 13 ms and 19 MiB; a 100 MB log in the Large File Viewer in 21 MiB, as a buffer 127 MiB), with the numbers in the [performance guide](docs/performance/index.md) (T830). [LSP spec](crates/vix-lsp/spec/index.md).

- Added: **named debug targets** (T821). `[[debug]]` tables in `.vix/run.toml` name an adapter (by `adapter_id`), a prerequisite (`before`: run configurations or tasks), a program, arguments, a working directory and environment; **Run → Debug Target…** runs the prerequisite and starts the adapter only when it succeeded, whatever file is active, so a breakpoint in another package's file stops there. **Start or Continue** (`F5` in the VS Code keymaps; `Shift+F5` stops) continues a paused session or starts the last, the only or a picked target. The rust-analyzer **Debug** lens now works: it builds the test or binary and debugs the executable. **Project → Import VS Code Tasks and Launch…** previews what `.vscode/tasks.json` and `launch.json` would add (a documented subset), listing unresolved variables, extension task types and unsupported fields, and appends it to `run.toml` on Enter; a workspace whose trust was declined does not save (all 15 locales). [Tasks spec](crates/vix-tasks/spec/index.md), [DAP spec](crates/vix-dap/spec/index.md), [Debugger guide](docs/debugger/index.md).

- Fixed: Git → Review Range… comments stay with the commit they were written on. When you review `main..feature` again after `feature` moved on, a comment follows its line (by its text, and by the diff lines above it when the text appears more than once) instead of sitting on whatever line now has its old number; one whose line changed, went away or became ambiguous is kept as outdated, listed under the review's title with the code it was written on (still editable there), counted in the status line, and exported marked as outdated with its commit. The export names the reviewed commit and shows each comment's surrounding diff lines (all 15 locales). Library: `vix_review::BoundReview`, `Anchor`, `EXCERPT_LINES`; `vix_git::review_revision`. [Review spec](crates/vix-review/spec/index.md).

- Test panel: every test keeps its own identity (runner, cargo target or pytest file, package, case), so `tests::round_trip` failing in `src/lib.rs` and passing in `tests/it.rs` are two rows and the failure is kept. The run gets its own outcome: a compile or pytest collection error, a crash, a runner that found no tests, output Vix does not recognize, and a cancelled run each say so instead of showing an empty or all-passing panel. New in Tools and the palette: **Next Failed Test** (opens the failure's source), **Rerun Selected Test** (`cargo test -p … --lib -- --exact …` or `python -m pytest -v file::case` for just that case, folded back into the panel) and **Show Test Output** (the captured output at that test's lines). Test-at-point and the "Run test" code lens now fill the panel the same way, and pytest's `[100%]` progress suffix no longer hides a result (all 15 locales). [Test runner spec](crates/vix-test-runner/spec/index.md), [Tasks spec](crates/vix-tasks/spec/index.md).

- Fixed: **Project → Repeat Last Task** runs the command where it first ran. A subproject command (`project.subproject.*`) repeated while a file of another package was active ran at the workspace root, and a `tasks.toml` task lost its `matcher`, so the diagnostics and Next Error resolved against the wrong folder; the directory and matcher are now kept with the command (a command restored from a previous session still runs at the root with `auto`). Run configurations: a step's `cwd` no longer carries over to the steps after it, the failed compound member is named as `vix: <name> failed (<status>): <command>`, and on Windows a failed member now stops the rest of its stage and the dependent stage, names itself and fails the run (T817). [Tasks spec](crates/vix-tasks/spec/index.md).

- Fixed: a multi-file edit reports what really happened. Previewing a code action (`p` in the chooser) now keeps its edit behind the diff: Enter in the preview applies exactly what you reviewed and Esc cancels it (also LSP → Apply / Cancel Previewed Edit), and if a file changed since the preview nothing is applied and that file is named. A closed file that cannot be read or written is no longer skipped silently: the status line names the files that changed and those skipped, Messages gives each reason, and the new LSP → Revert Last Multi-File Edit puts every file back, keeping unsaved work a buffer held before the edit. A server's `workspace/applyEdit` is answered with the real result (`applied: false` and a `failureReason` naming skipped and changed files) instead of `applied: true` before anything was tried (all 15 locales). [LSP spec](crates/vix-lsp/spec/index.md).

- Contributors: Criterion benchmarks inside the hot pure crates, beside the App benches in `tui/benches/`: `vix-editor-core` (undo-tree push at its cap, select-all-occurrences and typing at 10,000 carets, a soft-wrapped frame), `vix-textops` (motion unit builders, symbols, cleanup), `vix-palette` (ranking 100,000 Quick Open paths), `vix-find-panel` (find, F3, replace-all and `:%s` up to 1,000,000 lines), `vix-diff-view`, `vix-org`, `vix-greedy-wrap` and `vix-review`; run one with `cargo bench -p <crate>`. Baselines are in the [performance guide](docs/performance/index.md). Fixed, found by them: once the undo tree had a branch, every edit's pruning scanned again every state the session had ever pruned, so undo-then-type editing got slower the longer a session ran; it now starts past them. [Test spec](spec/test/index.md), [Editor-core spec](crates/vix-editor-core/spec/index.md).

- Fixed: a workspace opened through a symlink (macOS's `/tmp`, or a symlinked project directory) no longer loses track of the active file's place in it. Open tabs hold the file's real path, so git's change gutter compared against an empty HEAD (the whole file read as added) and Stage/Revert Hunk failed with "outside workspace"; File History, Open at Revision and Diff with HEAD looked up an absolute path; Org's stored links, agenda lock and capture annotation, the directory editor, snippet `RELATIVE_FILEPATH`, the test-at-point command and its code lens, the project-replace review and the picker preview showed or used the whole absolute path; and a language server's `willRenameFiles` filters with a relative glob never matched a rename of the active file. Each now matches the root by either spelling. [Editor spec](crates/vix-editor/spec/index.md), [LSP spec](crates/vix-lsp/spec/index.md).

- Fixed: in a CJK locale a click on the menu bar opens the menu drawn under the pointer. Titles such as 文件 take two screen cells per character, but the layout and the click hit-test counted characters, so titles overlapped and clicks landed on the wrong menu; titles and dropdown entries are now measured in screen cells everywhere. [Menu spec](crates/vix-menu/spec/index.md).

- Fixed: the crash-backup recovery prompt names a workspace file by its workspace-relative path (absolute only for a file outside the workspace), as the status line does; an interrupted save's file too. [Hot exit spec](crates/vix-undo-store/spec/hot-exit/index.md).

- Fixed: the workspace trust prompt for a language server no longer says every server runs "build scripts, macros" (rust-analyzer's mechanisms) — for gopls, pyright and the rest it now says the server may run the project's own code or tools (all 15 locales). [LSP spec](crates/vix-lsp/spec/index.md).

- Fixed: the debugger now starts with lldb-dap, debugpy and the other adapters that send `initialized` only after `launch`. Vix waited for that event before sending `launch`, so with those adapters Run → Start said "Debugger started" and nothing ever ran; `launch`/`attach` now goes with the `initialize` response, and breakpoints and `configurationDone` follow `initialized`. [DAP spec](crates/vix-dap/spec/index.md).

- Fixed: typing the words of a command in the palette finds that command first. `>server log` ranked "Tools › Insert › Org › Verbatim =" (whose scattered letters came earlier) above "Show Server Log", so Enter typed `==` into the buffer; a term that occurs whole now scores as that run, and the whole query found as written earns a bonus. [Palette spec](crates/vix-palette/spec/index.md).

- Fixed: Run → Continue, Step and Pause with no debug session say "Not debugging. Run → Start." instead of doing nothing, and Run → Stop no longer reports "Debugger stopped" when nothing was running. [DAP spec](crates/vix-dap/spec/index.md).

- Fixed: Ctrl chords no longer type into prompts or the palette query: Ctrl+U in the seeded Rename Symbol prompt used to append a literal `u` to the new name. [Overlay spec](spec/overlay-priority/index.md).

- Fixed: Enter on a tab-indented line (Go, a Makefile) keeps its tab. The new line's indent was rebuilt from the configured four-space unit, which counted no indent there and started the line at column 0. [Editor-core spec](crates/vix-editor-core/spec/index.md).

- Fixed: the hover tooltip no longer shows markdown code-fence lines (```` ```go ````) around the signature gopls and rust-analyzer send. [LSP spec](crates/vix-lsp/spec/index.md).

- Fixed: at 80 columns the menu bar keeps every menu (Help was cut off) by dropping one padding column per title when the bar would not fit, and the command palette, Keyboard Shortcuts and Keybindings overlays wrap their key hint instead of losing "Tab accept   Esc close" off the edge. [Menu spec](crates/vix-menu/spec/index.md).

- Fixed: "Opened …" on the status line names a workspace file by its relative path also after Go to Definition or a search jump (it showed the whole absolute path, pushing the file name off a narrow status bar). [Editor spec](crates/vix-editor/spec/index.md).

- Fixed: a language server that is not installed or crashed for good now says so on the status line too, whole; the Messages dock cut "The rust language server is not installed. Run `rustup component add rust-analyzer` …" to its first 24 columns. [LSP spec](crates/vix-lsp/spec/index.md).

- Fixed: a tab with no file is titled in your language: the tab strip, buffer switcher and status bar used the English word "untitled" whatever the locale, and now use the translated one (all 15 locales). Clicking a tab now measures titles in screen cells, as they are drawn, so a wide title (a CJK file name, or 未命名) no longer sends a click on the next tab to the wrong one. Org markup that was drawn dimmed (link brackets and targets, `#+` keyword and comment lines) now uses a theme's semantic `dim` color when it sets one, so in High Contrast it keeps 7:1 instead of relying on the terminal's dim attribute. [Editor spec](crates/vix-editor/spec/index.md), [Org spec](crates/vix-org/spec/index.md), [Accessibility spec](spec/accessibility/index.md).

- Accessibility: the terminal's own cursor now follows the focus, so a terminal screen reader or magnifier knows where you are. Vix used to hide it on every frame and paint its own caret; now it sits on the editor caret, at the end of a find or prompt field, on the highlighted item of a menu, chooser or list, or at the top-left of a dialog. `terminal_cursor = "steady"` also stops it blinking (the one motion Vix has; your cursor shape comes back on exit), `"hidden"` keeps the old look. Change gutters no longer tell added, modified and deleted lines apart by color alone: they draw `+`, `~` and `_` (coverage: `▎`, `~`, `!`). The High Contrast theme now meets WCAG AAA (7:1) for every pair it defines: themes gain an optional `"semantic"` section for dimmed text, diagnostic severities and version-control states, which High Contrast sets, replacing the 2.2:1 hint blue, 3.6:1 error red and the terminal's dim attribute it used to inherit. View → Grow Panel / Shrink Panel resize the focused dock from the keyboard. New `screen_reader = true` keeps every status message in the Messages dock and adds the words "modified" and "changes" to the status bar's icon-only marks (all 15 locales); a narrow status bar keeps the unsaved mark. [Accessibility spec](spec/accessibility/index.md), [docs](docs/accessibility/index.md).

- Fixed: a workspace folder with hundreds of thousands of direct entries no longer freezes Vix on startup or on every explorer refresh. The file explorer reads at most 150,000 entries of one directory (the file finder index's cap; the local authority stops reading there, through the new `Authority::read_dir_limited`) and shows the first 5,000 in its usual order, then one dimmed "… N more not shown" row (every locale), which opens, renames and deletes nothing. [Left dock spec](crates/vix-left-dock/spec/index.md).

- Fixed: the AI command's prompt file and the branch-description file no longer pile up in the temporary directory. Each is now a `vix_fileops::PrivateTempFile`, deleted when the command that reads it finishes, fails to start or is cancelled, and on quit; the branch description's was never deleted, and the AI's stayed behind when Vix quit while the command ran. [File-ops spec](crates/vix-fileops/spec/index.md).

- Fixed: a shared database's MCP tools no longer start a statement after the client-side deadline has passed. A fast query could still run and answer once, because the timeout looked at the clock only after first starting the query; this also made a `vix-db` test fail now and then on Linux CI.

- Contributors: several worktrees can run `scripts/check` at once without the semver step failing spuriously ("directory disappeared mid-run"). Its `cargo-semver-checks` target was one shared `~/.cache/vix/semver-target`, where one run removed or locked its scratch crates under another; it is now `./target.semver` in each worktree (ignored by git, removed with the worktree; `VIX_SEMVER_TARGET` still overrides it). Seeding the parallel doc target or a private target now clones under a run-private name and renames it into place, so two gates seeding one at once never delete each other's copy. [`spec/local-ci`](spec/local-ci/index.md).

- Contributors: the test suite no longer litters or stalls on the system temporary directory. Tests and the temporary files the app writes under test (`write_private_temp`, the tutorial) go to `vix_fileops::user_dirs::temp_dir()`, a `tmp` directory inside the per-process isolated root, now `vix-isolated-home/<pid>`, held by an owner lock and removed by the next test process once its own has ended; one `cargo test -p vix-tui` used to leave about 1,700 entries in `$TMPDIR` (over 790,000 had piled up on one machine) and now leaves none outside that one directory. Tests that only needed some `App` were rooted in `$TMPDIR` itself, so `App::new` listed every entry there and four of them ran for over an hour; each now gets a fresh, empty workspace removed afterwards (`test_scratch::ScratchApp`). [Test spec](spec/test/index.md), [file-ops spec](crates/vix-fileops/spec/index.md).

- Security: the 2026-12-01 quarterly audit. `snow` 0.10.3 fixes RUSTSEC-2026-0626 in the Cowork transport (a tampered, unauthenticated handshake message left the cipher state behind, a denial of service) and brings `curve25519-dalek` 5.1.0, so the RUSTSEC-2026-0620 ignore is gone from `deny.toml` and `matrix/deny.toml`; `gui/Cargo.lock` takes `cookie` 0.18.3 (RUSTSEC-2026-0594) and `heapless` 0.9.4. An ACP agent's request to run a command now shows the whole command line under the prompt's title, wrapped to the screen, each argument quoted as a shell word and invisible characters (bidirectional overrides, zero-width characters) written `<U+XXXX>`; the title alone was cut off at the prompt's width, so the tail of a long command, such as `sh -c 'echo ok         …; curl … | sh'`, could go unseen. A settings bundle can no longer turn format-on-save on for one language (`[languages.<id>] format_on_save`) while it is held back from changing `save.format_on_save`. Dependabot no longer ignores `vt100` updates past 0.16 (the workspace has been on 0.18 since November), and `fuzz/` declares a license so `cargo deny` can check it. [ACP spec](crates/vix-acp/spec/index.md), [settings bundle spec](crates/vix-settings-bundle/spec/index.md), [threat model](docs/threat-model.md#audit-log).

- Security policy: `url` 2.5.9 in `gui/Cargo.lock` (RUSTSEC-2026-0592, stack overflow in `Url::origin()`), `sha2` off yanked 0.11.2 in the root and `matrix/` lockfiles, and the `gui/` and `matrix/` advisory checks now use their own `gui/deny.toml` and `matrix/deny.toml` (`gui/deny.toml` ignores the GUI toolkits' unmaintained transitive crates, each with a dated reason). [CI spec](spec/ci/index.md).

- Security: an audit-remediation pass over trust boundaries. The read-only check `db_query` runs for MCP clients now lexes SQL per engine (`check_query_for`): `#` is a comment only in MySQL (in PostgreSQL `#`, `#>` and `#>>` are operators), block comments nest only in PostgreSQL, PostgreSQL dollar quotes and `E'…'` strings, MySQL backslash escapes and `/*! */` bodies, and SQLite `[…]` identifiers are all read as the server reads them, so a query that hides a second statement in what one engine thinks is a comment is refused; a write inside `DO $$ … $$` still asks for confirmation. A workspace's `.venv` is activated only once the workspace is trusted (its `bin` on `PATH` could shadow tools), and a `.venv` now raises the trust prompt. An ACP agent's `terminal/create` is refused when it sets a loader- or startup-injection variable (`LD_*`, `DYLD_*`, `BASH_ENV`, `NODE_OPTIONS`, …), and the approval prompt shows every environment override and the working directory. Settings-bundle import no longer takes any command, endpoint, credential or trust field from a bundle (the current values are kept) and writes `config.toml` owner-only; an `.http` `< file` body may not follow a symbolic link out of its folder, and a request with a `Cookie`/API-key header does not follow redirects; `vix --mcp` refuses JSON-RPC lines over 16 MiB and more secret files (`.envrc`, `.npmrc`, `.pypirc`, `*.kdbx`, `*.jks`, `.aws/`, `.kube/`, `.docker/`); Prettier never runs in an untrusted workspace; git runs with fsmonitor, external diff and `ext::`/`fd::` transports off; Cowork handshakes have overall deadlines and secrets are zeroized; `gui/Cargo.lock` moves to `libsqlite3-sys` 0.40 (RUSTSEC-2026-0459), and `cargo deny` now checks the `gui/` and `matrix/` lockfiles too. [DB spec](crates/vix-db/spec/index.md), [MCP spec](spec/mcp-server/index.md).

- Fixed: runtime correctness from the same audit. A panic restores the terminal's extra modes, and `suspend` re-enters raw mode without stacking panic hooks; every desktop GUI installs the crash-report hook. Undo history is capped by pruning its oldest linear stretch in constant time per edit (the root moves forward; undo stops there; persistent undo still restores). Syntax highlighting gives the innermost Tree-sitter capture precedence, while LSP semantic tokens still win over Tree-sitter. The Large File Viewer splits a line longer than its cap into virtual lines at the same places whether scrolling down, up or jumping (go-to-line still counts real lines), strips a BOM and cuts lines at display width. An AI CLI command that prints more than 16 MiB is killed and reported, and quitting can no longer hang on it; LSP and DAP servers are stopped on exit; `ai_command_line` no longer expands a `{file}` that appears inside the prompt text itself. [Editor-core spec](crates/vix-editor-core/spec/index.md), [Large File Viewer spec](crates/vix-large-file/spec/index.md).

- Contributors: ten more fuzz targets (`acp_wire`, `cowork_invite`, `fhir_parse`, `hl7_message`, `irc_wire`, `jwt_decode`, `mcp_jsonrpc`, `modeline`, `org_parse`, `snippets_json`; 28 in all, each with a seed corpus). GitHub CI gains a `scripts-tests` job running the thirteen `scripts/test-*` suites, the binary-size job reports its size and delta in the job summary instead of a PR comment, and `vix-authority` and `vix-large-file` stay under `cargo semver-checks`. [CI spec](spec/ci/index.md), [fuzzing](fuzz/README.md).

- Release: the custom release jobs no longer get the whole release plan in their environment. With 3.1.0's long release notes the plan was 188 KB, past Linux's 128 KB limit on one environment string, so the SBOM, Homebrew, npm and Linux-packages jobs failed before their first step and the release had to be finished by hand. The publish jobs now get only the tag and `sbom.yml` only the planned artifact names. [CI spec](spec/ci/index.md).

- Release: `publish-npm.yml` can be run by hand for an existing release (`workflow_dispatch` with the tag, behind the release-evidence gate), like the Linux packages and Homebrew workflows; 3.1.0's npm package was published this way, with `NPM_TOKEN`. It also publishes the package by a `./` path: npm 11 read `npm/vix-tui-npm-package.tar.gz` as a GitHub `user/repo` shorthand and refused to fetch it.

- Fixed: an Org table formula result or **Sum** of a small negative number (one that rounds to `-0.00`) shows `0` instead of `-0`, and contact-link completion also works in a `.ORG` file. [Org table spec](crates/vix-org-table/spec/index.md).

- Contributors: about 200 new tests from the audit's coverage pass, reviewed so that none touches the real terminal, the OS keyring, the user's `$SHELL`, a real mount point's trash or the network beyond loopback, and that each one waiting on a worker has a deadline that holds under load; tests that need `git`, `im`, `dap` or `image` are built only with that feature, so `--no-default-features` builds and passes. Production code in the same pass trades re-lookups of the active tab for one borrow, with unchanged behavior.

- Contributors: two tag-only CI failures are fixed. The minimal release's static Linux build (`release-minimal.yml`) installed the musl target for `stable` rather than the toolchain `rust-toolchain.toml` pins, so 2.1.0 and 3.1.0 shipped no `vix-minimal-*` archives. And two `vix-authority` agent tests on Windows expected `\` separators where the agent sends `/` by design.

## [3.1.0] - 2026-11-30

- Contributors: CI is green again on Linux and Windows. The freedesktop trash code indexed a hex table, which `vix-fileops` denies (`clippy::indexing_slicing`) and which only a Linux build compiles; the Matrix helper used `map(..).unwrap_or_default()` where clippy now wants `map_or_default`.
- Security policy: `deny.toml` ignores RUSTSEC-2026-0620 (`curve25519-dalek` before 5.1.0 can compute wrong results in its AVX-512 backend), reached through Cowork's Noise transport (`snow` 0.10, which requires `curve25519-dalek` 4) and the Matrix helper; Vix builds on stable Rust without that backend, so it is not affected. The Matrix helper also ignores `chrono` being unmaintained (via `matrix-sdk` → `oauth2`). The SQLite advisory (RUSTSEC-2026-0459) and three `im` notices (via `loro`) no longer apply after the `sqlx` 0.9.1 and `loro` 1.19 updates, and their ignores are removed from the root `deny.toml`.
- Contributors: `scripts/check` no longer lets its self-test scripts write into its check report. Their stub and nested gates inherited `VIX_CHECK_REPORT` and appended their own lines, including fast-tier `clippy` and `test` lines marked skipped, so `scripts/attest` never produced a release-qualifying record. [`spec/local-ci`](spec/local-ci/index.md).
- **`cargo install vix`** (T883): the crates.io crate [`vix`](https://crates.io/crates/vix), until now a 1.7.2 stub that only said Vix had moved to `vix-tui`, is the real editor again. It installs the `vix` command by default, and one feature per desktop GUI adds that program: `cargo install vix --features egui` adds `vix-egui`, `cargo install vix --no-default-features --features iced` installs only `vix-iced` (features `gpui`, `egui`, `iced`, `gtk4`, `slint`, `bui`, `zgui`). Its crates.io page has its own README: what Vix is, a table of the features with each program's toolkit, license (`vix-slint` and `vix-bui` are GPL-3.0-only) and build needs, and every install route. `cargo install vix-tui` still works and builds the same command (Cargo refuses the second of the two without `--force`). The crate lives in the GUI workspace (`gui/vix`) and is published last, after `vix-tui` and every GUI, from the release after 3.0.0. To make that possible, the `vix` command's body is now the library function `vix::entry::run` (`tui/src/entry.rs`) and each GUI's is `vix_<toolkit>::run` in a new `src/lib.rs`; every `main.rs` only calls it, so behavior is unchanged. `scripts/check-binary-licenses` checks the crate's features, binaries and license and that the root workspace holds no GUI package. [Spec](gui/vix/spec/index.md).

- Linux packages for `vix-bui` and `vix-zgui` (T882): every release now has their `.deb`, `.rpm` and Arch packages for x86_64 and aarch64 (`sudo apt install ./vix-bui_*_amd64.deb` and so on), beside the other GUIs'. They have no release archives, so the Linux-packages workflow builds them first on the release's glibc 2.35 runners with the new `scripts/desktop-apps archives`, the build the AppImage job uses, and packages that build unchanged. `vix-bui` (GPL-3.0-only) needs the C++ runtime and recommends libX11 and fontconfig; it runs on X11 or XWayland. `vix-zgui` needs fontconfig and recommends the Wayland or X11 and Vulkan libraries. A failed build of one leaves only that package out and fails the run after the upload. New `scripts/gui-build-deps` is the one list of GUI build libraries for the GUI, AppImage and package workflows. [Linux packages spec](spec/linux-packages/index.md).
- Linux packages (T881): the `.deb`, `.rpm` and Arch packages' app launcher entries name each desktop app by its package, `vix-egui` and so on, instead of `Vix (egui)`, matching the Homebrew casks; they also say `GenericName=Text Editor`. [Linux packages spec](spec/linux-packages/index.md).
- apt and dnf repositories for the Linux packages, built but not yet published (T669). New `scripts/build-package-repos` writes a static, signed APT repository (`dists/stable` with `Packages`, `Release`, `InRelease` and `Release.gpg`, written from each `.deb`'s own control file) and an RPM repository (`createrepo_c` from `PATH` or a pinned `fedora:41` image via podman or docker, with `repomd.xml.asc`), the public key as `vix-archive-keyring.gpg` and `vix.asc`, and ready-made `vix.sources` (deb822, `Signed-By`) and `vix.repo` files; it keeps the five newest versions of each package. It signs with the key in `VIX_PACKAGES_GPG_KEY` in a throwaway `GNUPGHOME`, and with that key set `scripts/build-linux-packages` now signs every `.rpm` (nfpm `rpm.signature`). A new `package-repos` job in `linux-packages.yml` publishes the tree to the repository named by `VIX_PACKAGES_REPO` once the maintainer adds the key, `VIX_PACKAGES_TOKEN` and that repository; until then it prints a notice. New check step `test-build-package-repos`. User setup: [Linux package repositories](docs/linux-repositories/index.md). [Linux packages spec](spec/linux-packages/index.md#package-repositories).
- Monorepos: when a whole-repository `git status` takes longer than 200 ms and `core.fsmonitor` is unset, the Messages dock says so once per repository and names `git config core.fsmonitor true` and `git config core.untrackedCache true` (on the 100,000-file fixture of [`spec/git-monorepos`](spec/git-monorepos/index.md) they take status from 359 ms to 38 ms) (T800h). Vix only reads the setting and never changes your git configuration; an explicit `core.fsmonitor false` is respected. [`vix-git` spec](crates/vix-git/spec/index.md#the-file-system-monitor-hint-t800h).
- Monorepos: language servers hear about edits to subproject manifests (T800g). The once-a-second watched-files poll already sent `workspace/didChangeWatchedFiles` for the workspace root's `Cargo.toml`, `Cargo.lock`, `package.json`, `tsconfig.json`, `pyproject.toml`, `go.mod`, `go.sum` and `deno.json`; it now also stats them in the open files' subprojects (found by walking up, as T800c does) and in every directory the file index holds one in, at most 256, where a server's registered watcher (such as `**/Cargo.toml`) covers them. Editing `services/p20/Cargo.toml` in a terminal now reaches rust-analyzer even in a tree too large for the recursive watcher scan. [Language server spec](crates/vix-lsp/spec/index.md#file-operations-and-watched-files-t623).
- **Git → Code Owners** says who owns the active file, and **Tools → File Information** shows a *Code owners* row (T800i). Vix reads the repository's `CODEOWNERS` (the first of `.github/`, the top level, `docs/` and `.gitlab/`), matches the file with gitignore-style patterns where the last match wins, and gives each GitLab `[Section]` its own owners; the status line names the file and the rule's line. It works with a workspace opened below the repository's top level and on a remote workspace. New in `vix-git`: `CodeOwners`, `OwnerRule`, `OwnerSection`, `OwnerMatch`, `codeowners_location` and `repo_toplevel`, with a `codeowners` fuzz target; new `code_owners_row` in `vix-file-information-panel`. [Git spec](crates/vix-git/spec/index.md#code-owners-t800i)
- Inline blame no longer slows down moving through a file (T800e). With **Git → Toggle Inline Blame** on, every move to another line ran `git blame` before Vix took the next key: about 115 ms per key with `j` held on the 1,000-commit fixture of [`spec/git-monorepos`](spec/git-monorepos/index.md), longer than the key repeat. The blame now runs in the background once the cursor has rested on a line for 150 ms, so a held key returns in under 0.1 ms and only the line it stops on is blamed; an answer for a line the cursor has left is not shown, and answers are cached per file, `HEAD` revision, buffer revision and line, so going back to a line shows its note at once. New `App::inline_blame_busy` and `App::wait_for_inline_blame`; `monorepo_probe --blame FILE` times a held `j`. [Git spec](crates/vix-git/spec/index.md#inline-blame-t800e).
- Homebrew on Linux (T880): `brew install vix-egui` (and `vix-gpui`, `vix-iced`, `vix-slint`, `vix-bui`, `vix-zgui`) now also works on Linux, x86_64 and aarch64: the cask installs `~/Applications/vix-egui.AppImage` and its desktop entry, so the app launcher, app chooser and Open With list the app as `vix-egui` (for text and common source files; Open With opens the chosen file). Each release carries `<name>-x86_64.AppImage` and `<name>-aarch64.AppImage` with a `.sha256` each, made from the release's glibc builds (built in the job for `vix-bui` and `vix-zgui`) with pinned, checksum-verified appimagetool, AppImage runtime and linuxdeploy. `vix-gtk4` has no AppImage (bundling GTK 4 is not reliable) and its cask stays macOS only. One cask per app, with `on_macos` and `on_linux` parts, from the same template; the macOS casks now say `depends_on macos: :big_sur` (Homebrew deprecated the `">= :big_sur"` form). `scripts/macos-app` and `scripts/test-macos-app` are now `scripts/desktop-apps` and `scripts/test-desktop-apps` (check step `test-desktop-apps`), `packaging/macos/apps.json` is `packaging/apps.json`; new `packaging/linux/`. Not yet run on a real release. [Casks spec](spec/brew/casks.md#linux).
- Homebrew (T879): `brew install vix` (after `brew tap vixide/tap`, or `brew install vixide/tap/vix`) installs the `vix` command; the formula was `vix-tui`, and the tap's `formula_renames.json` maps that name to `vix`, so `brew upgrade` moves an existing install over. Each of the seven desktop apps is now also a macOS app bundle, shown as `vix-egui`, `vix-gpui`, `vix-iced`, `vix-slint`, `vix-gtk4`, `vix-bui` or `vix-zgui` in Finder, Launchpad, Spotlight and Open With (for text and source files), and a Homebrew cask of that name: `brew install vix-egui` puts `vix-egui.app` in `/Applications` and `vix-egui` on the `PATH`. `vix-gtk4` (which pulls in Homebrew's GTK 4), `vix-bui` and `vix-zgui` are Apple silicon only. The apps are ad-hoc signed, not notarized: macOS asks before the first start, and the cask says how to allow it. The GUIs no longer have Homebrew formulas, which would shadow their casks; a formula install needs `brew uninstall` before the cask. Open With starts the app but does not open the chosen file yet. New `.github/workflows/publish-homebrew.yml` replaces dist's Homebrew job; new `scripts/macos-app`, `scripts/test-macos-app`, `packaging/macos/` and `packaging/homebrew/cask.rb.in`; new spec [`spec/brew`](spec/brew/index.md).
- Contributors: a hung Docker daemon no longer stalls `scripts/check` (T876). `scripts/test-check-linux`, meant to need no container engine, still asked the real `docker` for its memory and CPUs in its dry-run cases and waited 45 minutes on a hung Docker Desktop; it now uses a stand-in and finishes in about 2 seconds.
- In a native agent conversation, **Ctrl+L** opens the waiting follow-up prompts and pauses their delivery (T877). **Alt+↑**/**Alt+↓** (or **Ctrl+↑**/**Ctrl+↓**, which macOS keeps for Mission Control) move the selected prompt, **Delete** removes it and **Enter** recalls it whole into an empty composer; **Ctrl+P** resumes. The new order is saved at once and kept across a restart. [Agent guide](docs/ai-agents/index.md#queue-follow-ups)

- Native agent handoffs show and send only what you can see (T874): each message of the excerpt is quoted with `> `, so a reply cannot pose as your own message, and invisible Unicode characters (tag characters, zero-width spaces, direction marks) are left out of both the preview and the sent prompt. [`spec/ai-agents`](spec/ai-agents/index.md) is now an overview with pages on [providers](spec/ai-agents/providers.md), [storage](spec/ai-agents/storage.md), [worktrees](spec/ai-agents/worktrees.md), [follow-ups](spec/ai-agents/follow-ups.md), [handoffs](spec/ai-agents/handoffs.md) and [security](spec/ai-agents/security.md).
- Contributors: `scripts/check`'s parallel documentation build (`target.par-doc/`) is now ignored by git (T878); in a worktree it showed as about 116,000 untracked files and slowed the gate's last step by 20 minutes.
- `docs/reference/quality-metrics.md` rounds its line counts (T873): the summary's lines of Rust to the nearest 1,000 and the per-crate *src* and *tests* columns to the nearest 100 (`<50` for a few lines), so an ordinary edit no longer makes the generated page stale and a rebased branch no longer fails the gate's generated-reference step. Test, crate, translation-key and allowlist counts stay exact. [Test spec](spec/test/index.md#quality-metrics-t833).
- Tests: the 29 standalone integration test files in `tui/tests/` are now modules of two binaries instead of 29 (T875, redoing the maintainer's `chore/fold-tui-tests` on current `main`): `tui/tests/main.rs` (one link step and one process), and `tui/tests/authority.rs` for the tests that install a fake authority in the process-wide slot, where each takes one shared lock. Run one file with `cargo test -p vix-tui --test main <module>::` (the Jupyter tests: `cargo test -p vix-tui --features jupyter --test authority jupyter::`). The same 2,554 tests run, once each; the snapshot files are now named `main__snapshots__*.snap`. The sandbox tests that re-execute their own binary now name themselves with the module path and fail when the child ran no test, which a plain fold would have let pass silently.
- Monorepos: search, grep, Git status, the Git panel and the log can be limited to the active file's subproject (T800d). **Git → In Subproject** has **Status**, **Changes…**, **Log** and **Grep…**, which add `-- <dir>` (on the 100,000-file fixture of [`spec/git-monorepos`](spec/git-monorepos/index.md) status 359 ms → 23 ms, `git grep` 1.86 s → 59 ms), and **Project → Subproject → Search in Subproject…** opens Search in Workspace with its path filter set to the subproject. For a workspace opened below the repository's top level, **Git → In Workspace Folder** offers **Status** and **Changes…** limited to it (`-- .`). In the Git panel, `f` cycles its filter: whole repository, workspace folder, subproject; **Git → Changes…** still opens on the whole repository. Each has a palette entry. New in `vix-git`: `PathScope`, `merge_scoped_status`, `status_in` and `workspace_prefix`; the `monorepo_probe` example times the scoped panel and search.
- Saving in a large git repository no longer waits for `git status` (T800a). A save, a rename and a finished command used to read the whole repository's status on the UI thread before Vix took the next key: 436 ms per save on the 100,000-file fixture of [`spec/git-monorepos`](spec/git-monorepos/index.md). They now ask for a background refresh, and a save returns in about 10 ms; requests in one frame (**Save All**, a rename that writes several files) share one run, the branch and Git panel rows follow when it lands, and a gutter against the saved file or the index updates at once. Opening the Git panel, git actions and switching workspace still read git state straight away. New `App::request_git_refresh` and `App::wait_for_git_refresh`; the `monorepo_probe` example now times a save.
- Fixed: Vix's own `git status` could make your `git add` or `git commit` fail with *Unable to create '.git/index.lock'* (T800b). Every read-only git run (`status`, `diff`, `log`, `blame`, `show`, `rev-parse`, `ls-files` and a few more) now sets `GIT_OPTIONAL_LOCKS=0`, so it never takes the index lock; the writing ones are unchanged. With `core.untrackedCache` on, the cache is then saved only by your own git commands. New in `vix-git`: `READ_ONLY_SUBCOMMANDS`, `git_subcommand` and `is_read_only`.
- Fixed: **Project → Subproject** found no subproject for a file whose manifest the file index did not hold yet (T800c). The index lists the first 5,000 files at once and the rest in the background, up to 150,000, so in a large monorepo a file in `services/p20` reported *no subproject* right after it opened, a nested one could resolve to its parent, and past the cap it never resolved. The nearest subproject now comes from the active file's own directories, walking up to the workspace root and asking the workspace's authority which project-type markers exist (one batch, a single round trip on a remote machine); **Find File** lists the subproject's own files while the index is still being built. A manifest a sparse checkout leaves out is not found. New `vix_tasks::subproject::marker_paths_above` and `nearest_subproject_from_markers`, and `App::palette_file_scope`; the `monorepo_probe` example prints the subproject Find File chose. [Tasks spec](crates/vix-tasks/spec/index.md#subprojects).
- Research: what a large git monorepo costs Vix (T800). [`spec/git-monorepos`](spec/git-monorepos/index.md) measures a generated 100,000-file, 40-subproject repository: every save waits on a whole-repository `git status` on the UI thread (404 ms with git's defaults, about 50 ms with `core.fsmonitor`), that status takes git's optional `index.lock` and made 8 % of concurrent `git add` runs fail, **Project → Subproject** can miss the active file's subproject until the background file index is complete, and scoping search, `git grep` and status to one subproject is 16–34× faster. A sparse checkout's out-of-cone files do not look deleted. The findings are tasks T800a–T800i; a new `monorepo_probe` example times the real code paths on any checkout.
- **Project → CMake** (T799): CMake projects (`CMakeLists.txt`) get their own submenu. Choose the configure preset from `CMakePresets.json`/`CMakeUserPresets.json` (with `inherits` and `${sourceDir}` macros) or none, the build type, the build target (`all` or any target) and the launch target (an executable), each from a picker; the choices are kept in the `[cmake]` table of `.vix/project.toml`, per preset, with each launch target's `args`, `cwd` and `env`, and shown in the status bar. Configure asks the CMake File API for the target list (`codemodel-v2`, `cache-v2`) and exports `compile_commands.json`, and the built-in `clangd` is pointed at the build directory. Build, Clean, Install, Test (`ctest`), Run Test… (a picker over the CTest tests), Test at Point (GoogleTest, Catch2, doctest and Boost.Test cases), Run (build, then start the program with its arguments, directory and environment) and Debug (build, then start it under the C/C++ debug adapter) all run through the task runner, with compiler errors in Next Error and the Problems panel, and the Project lifecycle commands and `C-c p c …` chords run the CMake commands in a CMake project. Nested `CMakeLists.txt` directories are no longer listed as subprojects. New `vix_tasks::cmake` module and `vix_dap::Dap::start_launch_with`. [Tasks spec](crates/vix-tasks/spec/index.md#cmake-projects-t799).
- The calendar's first weekday is configurable (T797). Set `calendar_first_weekday` in `config.toml` to any day from `"monday"` to `"sunday"` (or `"mon"`..`"sun"`), independently of the UI language; a config without it keeps the Monday start, and **Vix → Reload Settings** applies a change at once. The weekday header, where each date is drawn and what a click inserts all come from the same grid, so a click and **Enter** on a day insert the same date. New `vix-calendar-panel` items: `month_grid_from`, `weekday_order`, `weekday_header`, `parse_first_weekday`, `Calendar::grid_from` and `Calendar::select`.
- Snippets resolve the TextMate/VS Code variables (T802), in snippet files and in language-server snippet completions alike: `$TM_FILENAME`, `${TM_SELECTED_TEXT:default}`, `$CURRENT_YEAR` and the rest of the date and time set, `$CLIPBOARD`, `$WORKSPACE_NAME`, `$RELATIVE_FILEPATH`, `$UUID`, `$RANDOM`, `$LINE_COMMENT` and the block-comment tokens, among 34 standard names, with the conditional forms `${NAME:+text}`, `${NAME:-text}` and `${NAME:?a:b}` and transforms such as `${TM_FILENAME/(.*)\..+$/${1:/pascalcase}/}` (`/upcase`, `/downcase`, `/capitalize`, `/pascalcase`, `/camelcase`, the `g`, `i`, `m` and `s` options). An unknown variable is inserted as a placeholder named after it, as in VS Code. In a remote workspace the path variables are the remote paths. [Snippets spec](crates/vix-snippets/spec/index.md#variables-t802). **Compatibility:** a `$NAME` meant literally in a snippet file now resolves; write `\$NAME` (`"\\$NAME"` in JSON) instead. The one such snippet shipped with Vix, the `application/json` "JSON Schema" example's `"$schema"`, is now escaped. New in `vix-snippet-tool`: `parse_with_variables`, the `Variables` trait, `NoVariables`, `VARIABLES` and `is_known_variable`.
- The desktop app `vix-egui` is the production candidate among the seven GUIs (T871, audit PQ-10), qualified on macOS on Apple silicon; its other targets stay candidates until checked in a real window. It now saves the same local, scrubbed crash report as the terminal app (it saved none before), names itself in the report (`frontend: vix-egui`; the terminal app's reports say `frontend: vix`) and says on its next start that a report is waiting. Nothing is sent. New tests start the real binary with a synthetic crash in a throwaway home folder, and edit, save and reopen a file through the window's own input path; a new non-advisory CI job repeats that in a real macOS window. Fixed with it: a scripted `space` in the GUI render smoke test typed nothing. See [the GUI spec](gui/spec/index.md).
- Fixed: the links in the security policy pointed to the wrong place in the documentation site, where `SECURITY.md` is included as a page (T872). They are now absolute, and `scripts/check-docs` fails on a link in an included file that only works from one of the two places.
- Typing in **Search in Workspace** no longer waits for the search (T869, audit PQ-08). Each keystroke used to scan every file before Vix read the next key: about 140 ms per key in a 10,000-file project the first time, more on a slow disk. The scan now runs in the background: a keystroke returns in under a millisecond, hits appear as they are found (the status line says *Searching…* meanwhile, and the previous hits stay listed until new ones arrive), a newer query or **Esc** cancels a search still running, and the results, their order and the path filters are unchanged. Unsaved buffers are searched as they were at the keystroke; **Enter** and **Alt+E** wait for the search in flight so they act on the query as typed. New `App::wait_for_workspace_search`, `poll_workspace_search`, `workspace_search_busy`, `workspace_search_timing` (`SearchTiming`) and `workspace_search_panel`; new `workspace_search/keystroke`, `first_result` and `complete` benchmarks and a `workspace_search_latency` example; numbers in `docs/performance`, ` Workspace search latency.
- Security: a verification guide for administrators, one route at a time (T870). [Verifying a download](docs/verify-release/index.md) says, for the release archives, the signed local release, the installers, the MSI, the Linux packages, the minimal build, Homebrew, npm, crates.io and the SBOMs, what produced the file, what to check it against, what that is trusted through, the command and the expected result, and which channels are not published. New `scripts/verify-release DIR` checks a downloaded release offline: the `SHA256SUMS` signature before its lines, then every checksum file, rejecting a changed, missing or uncovered file; `--require-signature` and `--record` (version, target, digest). Fixed: `SECURITY.md` said release artifacts were unsigned; it now says which are (the `scripts/release-local` manifest, 2.0.0) and which are not (tag-built releases, the MSI, the Linux packages).
- Fixed: choosing a row in the document-symbol, workspace-symbol, references or diagnostics list (a related-information row too) now lands on the right column after wide or emoji characters, whichever position encoding the language server uses. The rows kept the server's raw column plus one, which is right only for ASCII; each row now remembers the server's position and encoding and converts it against the target buffer when it opens, as a direct go-to-definition does, so an unsaved buffer and a file the jump opens for the first time both work. For `x` in `界💡x`, a UTF-8, UTF-16 or UTF-32 server's 7, 3 or 2 all reach column 3 (T795).
- Fixed: the save decisions read in English in 12 of the 27 languages (Italian, Korean, Turkish, Dutch, Vietnamese, Indonesian, Thai, Persian, Ukrainian, Greek, Klingon, Sindarin). Save As onto an existing file, a save whose file changed on disk, and a save refused because the file's encoding cannot hold a character are now translated in every language, together with what their answers lead to (the dialog title, the cancelled and kept status lines, the compare view) and the File menu's Save, Save As and Save with Encoding items they name. The overwrite question now says which keys answer it, `(y: overwrite, n: cancel)`, in every language. `tui/tests/i18n_keys.rs` checks each of these keys in every chooser language, its placeholders and key hints, and that a non-Latin path and an unmappable character render whole (T796). Fixed: closing the diff that **d** opened from a recovery prompt (an interrupted save or a hot-exit backup) brings the prompt back at once instead of on the next idle tick (T868).
- Codex and Claude Code conversations now accept queued follow-ups. Enter queues a prompt while the agent works. Ctrl+P pauses or resumes delivery and Ctrl+U recalls the next waiting prompt. Queues survive restarts. [User guide](docs/ai-agents/index.md#queue-follow-ups)

- Native Codex and Claude Code conversations can run in dedicated Git worktrees. The first prompt creates a branch from the current commit. Returning to the conversation reuses that checkout, including its uncommitted edits, in the terminal and all desktop GUIs. [User guide](docs/ai-agents/index.md) The rows appear only in a folder your current commit holds. A worktree conversation whose first prompt failed (Git refused, or the provider was not installed) can be reopened and retried instead of being stuck, and Vix refuses worktree conversations while a variable redirects Git elsewhere, such as `GIT_DIR` or `GIT_OBJECT_DIRECTORY` (T867).

- Native agent conversations can hand off context between Codex and Claude Code. In the receiving conversation, press Ctrl+R to select a saved conversation and review the exact prompt before sending. [User guide](docs/ai-agents/index.md#hand-a-plan-or-review-to-another-agent)

- Fixed: workspace Replace All could overwrite changes made after its preview, and missed matches the search panel did not show (T864). Confirming **Replace in Files**, **Structural Replace in Workspace** or the editable search results now writes a file only while it still holds the text the preview was computed from: a file edited after the preview (on disk, or a dirty buffer edited again) is left alone and offered again in a refreshed preview, a deleted one is not recreated, and the summary counts what was really replaced. Replace in Files now covers every matching file the path filter allows, not only the files among the panel's first 5,000 hits: two files of 5,001 matching lines each preview and replace all 10,002. While the workspace file list is still being built or was cut short, the preview says so and only `!` applies it, to the listed files.
- Fixed: a save that cannot reach the disk no longer risks the file (T865). When writing or syncing the new data to the temporary file fails (a full disk, an I/O error), the save fails with the file untouched and the buffer still dirty; it used to retry by truncating the file and writing in place. A save that must go in place (a hard-linked or another user's file, an unwritable directory) now first writes, reads back and checks a complete recovery copy, and fails with the file unchanged when it cannot keep one; it used to go ahead without a copy. A failed in-place write puts the original back. Interrupted-save copies use a new framed record (`VIXRECOVER 2`) that keeps any file name (a newline, non-UTF-8 bytes, any Windows name) and any contents exactly, and is published only after it validated, so a cut-off record is never offered. Older records are still read, but one whose file name is ambiguous is never written back to a guessed path. At startup each interrupted save is offered in the recovery prompt: **r** restores the copy (or, when its file cannot be established, opens it in a new unsaved buffer to save where you choose), **d** shows the diff, **x** discards it, **n** decides later. `vix-fileops` adds `RecoveryRecord`, `RecoveryFormat`, `Recovery::read` and `Recovery::restore_to`, and a test-only `fault-injection` feature.
- Release: signed gate evidence now names the checks that ran (T866). `scripts/check` records each check as run, skipped or delegated with its tool version, and `scripts/attest` signs that list (record format v2); a gate run without `cargo-hack`, `cargo-semver-checks` or CSpell still passes and attests for everyday pushes but says it is not release-qualifying. New `scripts/attest --verify --release` and the always-required `scripts/ci release-verify` accept only a record for the candidate's own tree with every release check run; `scripts/release-local` and every release route on GitHub (`release.yml` via dist's `local-artifacts-jobs`, the minimal archives, the container image, manual Linux packages, packaging), Codeberg and GitLab now refuse a tag without it.
- Fixed: four status messages (a failed test run, a FHIR request already in progress, an HL7 reply that does not match the message sent, an HL7 commit-only acknowledgement) read in English in every translated language; they are now translated in all 14, and `tui/tests/i18n_keys.rs` fails when any key lacks a translation in one of the 14 core locales (the old coverage floors sat far below the catalog's size). The `#[ignore]`-needs-a-reason lint now also reads `examples/` and `benches/` (T863).
- Security: secret scanning of git history and lower-volume Dependabot (T832, fourth slice). New opt-in `scripts/secret-scan-history` checks every line any commit added (all refs, or a revision range) against the rules in `scripts/secret-patterns`, so a secret committed and later deleted is still found; it prints the commit, file, line and rule, never the secret, and exits non-zero on a finding. The opt-in pre-push hook (`make hooks`) runs it over the commits a push adds and refuses the push on a finding. A run over the whole history found nothing. Dependabot now groups each week's minor and patch updates into one PR per ecosystem, with each major update in its own PR, and also watches the `gui/` and `matrix/` lockfiles. A [quarterly audit checklist](docs/threat-model.md#quarterly-audit-checklist) (advisories and licenses, dependency review, the history scan, the threat model and file-system audit, the hardening claims) is linked from `SECURITY.md`.
- Contributors: a quality-metrics dashboard (T833, last slice). The generated [Quality Metrics](docs/reference/quality-metrics.md) reference gives, for the workspace and each crate, lines of Rust in `src/` and `tests/`, test functions, property tests, `#[ignore]`d tests and flaky quarantine, plus fuzz targets, benchmark files, lint suppressions, the crate count per layer, each locale's translation completeness and the size of every allowlist (`PRINT_ALLOWED`, `SINK_ALLOWED`, secret-scan allows, equivalent mutants, ignored advisories). It is read from the source tree as text, with no build or network, by the same `cargo run --example list_commands -- --write` run, and `scripts/check` fails when it is stale; coverage, mutation score and flakiness stay with `cargo llvm-cov`, `mutants.yml` and `scripts/flaky-hunt`.
- Tests: property tests for buffer operations and three more parsers (T831, fifth slice). `vix-editor-core` checks inserts, removes, slices and every character/byte/line/`(row, col)` conversion against a plain `String` model, that an insert undone by a remove (and the reverse) changes nothing, that the shared-editing edit log replays to the same text, that `Code::changed_since` never misses a changed character, and that non-overlapping multi-caret edits give the same text in any order. The `.editorconfig` reader is checked against a naive model, modelines for bounds and Vim/Emacs round trips, the palette's `path:line[:col]` parser (Windows drive paths included) and the task problem matchers' locations in every built-in format for round trips. No bugs found.
- Fixed: the Windows installer definitions (`tui/wix/main.wxs`, `gui/*/wix/main.wxs`) still named the old help link after the homepage moved to https://vixide.github.io/, which would have failed the next release's `dist plan`; CI's drift check now covers every `dist generate` mode, not only the workflow.

- Security: every release now carries the CycloneDX SBOM of each desktop GUI (`vix-gpui.cdx.xml`, `vix-egui.cdx.xml`, `vix-iced.cdx.xml`, `vix-slint.cdx.xml`) next to `vix-tui.cdx.xml`. `dist` planned them, but its SBOM step only runs in the root workspace, so they were never written; a new `.github/workflows/sbom.yml` job writes them with the same pinned `cargo-cyclonedx`. New [incident-response playbook](docs/incident-response.md), linked from `SECURITY.md`: what the maintainer does from a vulnerability report to a fixed release (a draft GitHub advisory and its private fork, the patch release, the advisory, RustSec and changelog notices, `cargo yank`), each outward-facing step marked maintainer-only (T832, third slice).
- Contributors: the MCP server no longer depends on the command palette (T861). The offline symbol scan (`Symbol`, `symbols`, `symbol_in_line`) now lives in `vix-textops` as `vix_textops::symbol`; `vix_palette` keeps `Symbol`, `symbols` and `symbol_in_line` as thin wrappers over it, so its API is unchanged. Layering rule 5 now also keeps `vix-mcp-server` from reaching `vix-palette`.
- Contributors: the MCP server no longer depends on the Markdown preview or the outline panel (T860). Its `outline` tool parses Markdown headings itself, so each title is the heading's plain text (a linked heading no longer ends in `(url)`, a quoted one no longer starts with `│`, and a two-line setext heading is one title) and every heading has its source line. A fifth layering rule in `tui/tests/crate_layering.rs` keeps `vix-mcp-server` from reaching any panel, picker, preview or view crate. The other edge the layering report flagged, `vix-workspace-search -> vix-find-panel`, is kept and its reason is written in the workspace search spec.
- **AI → Agent Conversations…** starts and resumes native Codex and Claude Code conversations in a shared Vix panel across the terminal and desktop front ends. Enable the optional `ai-agents` Cargo feature. [User guide](docs/ai-agents/index.md) · [spec](spec/ai-agents/index.md) · [demo](docs/demos/ai-agents.gif) (recorded with the real `claude` and `codex`; `scripts/vhs_lite.py` gained VHS's `Wait` and `scripts/cast_to_gif.py` renders a cast without `agg`).
- Native agent conversations, reviewed: Vix no longer sets a Codex sandbox or approval policy or a Claude Code permission mode, so your own provider settings apply. Permission requests that arrive together are queued instead of the second being declined, a withdrawn one disappears, and each is shown as readable lines (the command, its directory and reason, or the file, the text replaced and its replacement; Codex file changes with their diffs). Codex questions Vix cannot answer are declined properly. Esc during a turn asks for a second Esc, which interrupts the provider, keeps your draft, and stops it and the commands it started within half a second; closing the panel or quitting does the same. A missing provider says so, and a provider that fails or exits shows the end of its error output. Decline with n or N. The chooser skips damaged conversations, lists without reading whole transcripts, and says when a conversation is open in another Vix window. Fixed in `vix-acp`: a very long line from an agent, split over many reads, was searched again from its start on every read; agent stderr is now kept as an 8 KiB tail instead of discarded, and the new `AgentProcess::spawn_isolated` writes on a thread and kills the agent's whole process group.

- Hot exit no longer pauses typing in a large file (T859). Once a minute, backing up a changed buffer over 4 MiB copied its whole text on the UI thread: about 120 ms and 67 MiB at 64 MiB. The text is now snapshotted in well under a millisecond and written by a worker thread straight from the buffer, with no copy, to the same atomic, owner-only file; a newer backup cancels an older one still being written, deleting a backup on save waits for any write in flight, and quit waits until every backup is on disk. Fixed: in a source file under the 8 MiB syntax limit, typing faster than the background reparse finished grew memory by about 0.13 MiB per key without bound (48 MiB over 400 keys at 7 MiB of Rust), and the next syntax tree could still hold text from before the edits: a cancelled Tree-sitter parse was being resumed with the newer text instead of started over. New `vix_fileops::write_atomic_private_with` and `vix_undo_store::hot_exit::BackupStore::write_chunks`; numbers in `docs/performance`, ` Hot exit and Tree-sitter after T858.
- Very large source files no longer hold gigabytes for syntax highlighting (T830, fifth slice). Measured at 1 to 64 MiB of Rust, opening and typing never waited on Tree-sitter (the parse already ran in the background, and each edit updated the tree incrementally), but its tree took about 42 bytes of memory per byte of text: a 64 MiB file held 2.7 GiB and took ten seconds to color. A file over 8 MiB now opens as plain text, and the status line says syntax highlighting is off for files over 8 MiB; the same 64 MiB file adds 73 MiB. Files up to 8 MiB are unchanged. New `vix_editor_core::code::SYNTAX_MAX_BYTES` and `syntax_off_for_size` on `Code` and `Editor`; numbers in `docs/performance`, ` Tree-sitter on very large files.
- Faster typing in very large files (T858). With the cursor anywhere below the top of a large file, the frame after each keystroke copied the whole buffer and scanned every line for declarations to fill the sticky-scroll header: about 7 ms per MiB (0.4 s at 64 MiB), and the copies stayed resident, so five keystrokes at 64 MiB grew Vix by about 320 MiB. The sticky-scroll header and the breadcrumb now read up from their line to the nearest declaration and remember what they saw across edits, and the horizontal scrollbar's widest-line width is updated from the changed lines instead of a rescan after each pause in typing. A keystroke and its frame now take about 0.2 ms at 64 MiB, as at 8 MiB, with no growth in memory (`docs/performance`, ` A keystroke in a very large file). New `vix_editor_core::code::Code::changed_since` and `vix_palette::symbol_in_line`.
- Contributors: a crate layering report and rules (T833, third slice). The generated [Crate Layers](docs/reference/crate-layers.md) reference lists every workspace crate with its layer (the longest chain of workspace dependencies below it), its direct workspace dependencies and how many crates depend on it; `cargo run --example list_commands -- --write` writes it from `cargo metadata` with no extra tool, and `scripts/check` fails when it is stale. `tui/tests/crate_layering.rs` enforces four rules the graph already keeps (nothing depends on `vix-tui`; only `vix-input` and `vix-tui` use `crossterm`; no `*-core`/`*-model` crate reaches a panel, picker, preview or view crate; no desktop GUI depends on another), naming the offending edge when one breaks; they are written down in the architecture overview's "Layering rules".
- Fixed: a project search opened while the background file index was still building searched only the first 5,000 files and was never refreshed; it now runs again when the full index lands.

- Faster workspace search in large projects (T830). **Find in Workspace**, **Search in Workspace (to dock)**, the TODO finder and Todo Tree and the fallback go-to-definition read files on every core instead of one at a time, skip files with no matching line before looking at each line, and no longer resolve every file's real path just to see whether an open tab shows it. Typing a query further skips the files the previous keystroke found nothing in while their size and modification time are unchanged. In a 100,000-file checkout a full search went from 3.7 s to 0.9 s and a keystroke that extends the query from 3.1 s to 0.2 s, with the same results in the same order (`docs/performance`, ` Workspace search in a large checkout). Remote workspaces still search with `rg` or `grep` on the remote host.
- CI and the local gate no longer retry a failing test: `.config/nextest.toml` sets `retries = 0` in both profiles (it retried once locally and twice in CI, which passed the run and only logged the test as FLAKY). A timing race now fails the run; confirm it with `scripts/flaky-hunt`, then fix or quarantine it.

- Tests: flaky-test hunting and quarantine (T831, fourth slice). `scripts/flaky-hunt` runs a test target, or the tests a filter picks, N times in a row, optionally with busy loops on every CPU or a second build running beside it, and lists each test that failed with the runs it failed in, so a suspected timing race is confirmed or ruled out in minutes. A known-flaky test that cannot be fixed at once is quarantined with `#[ignore = "flaky: T<n>, <reason>"]` naming an open task; `tui/tests/code_lints.rs` now fails on any `#[ignore]` without a reason and on a quarantine whose task is closed. Vix's own scripts never retry a failing test; nextest's existing retries are unchanged for now.
- Docs: architecture decision records in [`docs/adr`](docs/adr/index.md) for five decisions that shape the codebase: writing Vix in Rust, building on `ratatui` and `crossterm`, forbidding `unsafe`, the workspace of focused crates (including the two earlier layouts it replaced), and default-on capability Cargo features. Each gives its date and the commits and files it rests on, and says plainly where the history does not record why (T828, third slice).
- Long sessions hold less memory (T830). Every cache that could grow was measured by opening and closing 1,000 files (inventory in `docs/performance`, ` Caches over a long session); the ones that grew are now bounded. What Vix keeps per file beside its tabs (the last-seen disk time, the change gutter's HEAD copy, the language-server sync state) is dropped within a second of the file's last tab closing; before, 1,000 files left 1,000 HEAD copies and disk times behind. Fixed along the way: **Close All**, a preview tab replaced by the next preview and a deleted file's buffer never told the language server the file closed, so it and Vix kept the whole text of each one (667 of the exercise's 1,000); they now send `didClose`. Position History keeps the newest 100 jumps, as Vim's jumplist does (it kept every one), and each editor keeps syntax highlights for at most 256 screen ranges, least recently used first (scrolling a 2,000-line file kept 2,000). New `vix_editor_core::editor::HIGHLIGHT_CACHE_ENTRIES`.
- Memory-usage tracking (T830): the `VIX_PROFILE` frame profile now reports Vix's resident memory at the start, its peak and at the end, sampled once a second, and **Tools → System Information** shows *Vix resident memory*, both read through `sysinfo`, which Vix already used. New `vix_system_information_panel::resident_memory`.
- Contributors: the opt-in git hooks (`make hooks`) do more and no longer touch what you did not stage (T833, second slice). The `pre-commit` hook checks the staged content in seconds and changes nothing: it refuses unformatted staged Rust files (it used to run `cargo fmt` on the whole tree and `git add -u`, staging changes you had left out, and ran `prettier` on Markdown), staged files holding what looks like a real secret, new files over 1 MiB (`VIX_MAX_ADD_BYTES` raises it), and, when library code is staged, a failing `tui/tests/code_lints.rs`, compiled alone with `rustc` in about a second. The secret rules and allowlist moved from `tui/tests/secret_scan.rs` into `scripts/secret-patterns`, read by both the test and the hook, so they cannot drift. The `pre-push` hook now runs `scripts/check --tier fast` before an unattested branch push (`VIX_ALLOW_UNATTESTED=1`) and refuses it when that fails. `scripts/test-attest` tests both hooks in throwaway repositories.
- Security: the four open risks the T832 file-system audit recorded are closed (T857). Crash reports are written owner-only (`0600`) like Vix's other private files. Over SSH without the remote agent, copying a folder into an existing one replaces the symlinks inside it instead of writing through them, and a save refuses to follow another user's symlink in a shared sticky directory such as `/tmp`, as local saves do. A file an ACP agent proposed is checked again when you save it: if it has since become a link out of the workspace, Vix does not save it and says why in Messages.
- Security: a file-system audit of every place Vix checks a path and then acts on it (workspace trust, saves, the explorer's copy/move/delete/trash, remote authorities, Rhai plugins, the MCP server, ACP agents, backups and crash reports), recorded as a table in [`docs/threat-model.md`](docs/threat-model.md#file-system-audit-t832), fixed four ways around a check (T832, second slice). Pasting a file over a symlink of the same name in the explorer replaces the link instead of overwriting the file it points at, at any depth of a copied folder and over SSH for the top-level name; a dangling symlink there now asks first instead of silently creating its target. A save refuses to follow a symlink another user owns in a shared sticky directory such as `/tmp` (Linux's `fs.protected_symlinks` rule), so such a link swapped in after you open the file cannot redirect the save into one of your own files. An ACP agent can no longer name a dangling symlink inside the workspace that points outside it. The MCP server and ACP agents refuse `.GIT/…` and `.SSH/…` like `.git/…` and `.ssh/…`, for case-insensitive file systems.
- Fixed: valid JSON with a name longer than 1024 characters now opens in the JSON/YAML edit surface (**Edit → Mode → JSON…/YAML…**). The YAML parser that reads JSON refuses an implicit key that long; when it refuses the text and `serde_json` accepts it, the tree is read with `serde_json`, keeping key order, string keys and the T854 escapes on save (T855).
- Tests: the weekly mutation-testing workflow (`.github/workflows/mutants.yml`) now also covers the core crates `vix-editor-core`, `vix-fileops`, `vix-git`, `vix-lsp` and `vix-db`. All their mutants together (about 5,900) would take days, so each week it mutates only the code changed in the last seven days (`cargo mutants --in-diff`), split per crate into shards of at most about 200 mutants with a per-crate test timeout, so each job stays under the runner limit; a manual run can start from another ref or take every mutant. It reports the missed mutants in the job summary and uploads `mutants.out/`, and does not fail yet (T831, third slice).
- Docs: the [Org](docs/org/index.md) page is now a full reference (structure, tasks, agenda scope, capture templates, tables and `#+TBLFM:` formulas, column view, links and source blocks, export, contacts, the Emacs chords), and the [AI Chat Panel and Agents](docs/agent-panel/index.md) page covers the off switch, the `cli`, `anthropic`, `openai` and `ollama` providers, API keys in the OS keyring, what is sent and when, diff review and ACP agents (T828).
- Org → Capture → Contact… now also asks for a nickname and a note, so a captured contact has every field the org-contacts spec names (the template had drifted from it).

- Fixed: five problems found while writing the Org and AI references (T856). Org table **Copy Field from Above** (`S-RET`) increments a number as it copies it down (`3` → `4`), as Emacs's `org-table-copy-down` does by default; it used to copy it unchanged. The action reference (`docs/reference/actions.md`) and the every-keymap-binding test now include the agent (`ai.agent_*`), compare (`diff.*`), Insert, Draw, Surround, IM thread and Org emphasis/block actions: a new test in `tui/tests/action_catalog.rs` finds every dispatcher-shaped function in `tui/src` and fails until it is scanned or excluded with a reason. Tutorial 14 lists the `ollama` provider, the settings reference names all five built-in capture templates, and the Contacts page (`docs/contacts`) is written.
- Fixed: the JSON/YAML edit surface (**Edit → Mode → JSON…/YAML…**) no longer saves JSON that does not reopen when a key or string holds U+0085, U+2028, U+2029, DEL, a C1 control or U+FFFE/U+FFFF: they are written as `\u` escapes, because the YAML parser that reads JSON back takes the first three as line breaks and refuses the rest. Valid JSON files holding them raw now open too (T854). Value tags (`key: !custom x`) are kept and written back on save instead of dropped, shown before the value in the row, and kept when the value is edited; a YAML mapping whose only key is tagged (`!k x: 0`), which the YAML writer cannot write, is refused with its own message, as is a tag holding `,`, `[` or `]` (written `%5D` and so on), which it writes so the file does not reopen. New `SaveError::LoneTaggedKey` and `SaveError::UnwritableTag` (T853).
- **Highlight Word** marks the occurrences on screen (T852). It used to mark the first 500 in the buffer, so in a large file a common word could be marked only far above where you were looking; now it marks the visible rows first, then outward from them (still at most 500), and follows the view when you scroll. It looks at most 3,000 lines past the view each way, so a word found once costs the same in any file size: two cursor moves in an 8 MiB file went from 2.26 ms to 68 µs (`editor/word_highlight` bench).
- Fixed: the JSON/YAML edit surface (**Edit → Mode → JSON…/YAML…**) no longer loses or corrupts keys that display the same. YAML keys such as `1` and `"1"`, `true` and `'true'`, `!!str 1` and `1`, or two complex keys both shown as `?` used to collapse into one on save (and editing one could change the other); each key now keeps the form it was read in (its type and tag) and is written back unchanged. Saving as JSON, where every key is a string, refuses with a translated message, and saves nothing, when two keys would be written as the same name (it used to write the name twice, so the file no longer reopened) or a list or mapping is used as a key. A JSON name written plainly and as a `\u` escape is one name (RFC 8259); a document naming it twice is refused on open. New `vix_edit_value::Tree::save_text` and `SaveError` (T850).
- Faster **Highlight Word**, **Go → Matching Tag** and **Go → Word / Sentence** in large files (T851): they read the rope from the cursor instead of copying the whole buffer, with the same results as before. With Highlight Word on, a cursor move in an 8 MiB file cost about 20 ms (two whole copies and a char scan) and now about 1 ms at most (a byte search over the rope's chunks; `editor/word_highlight` bench); Go → Matching Tag there and back went from 83 ms to 3 µs, and Go → Word Next + Previous from 26 ms to 1.4 µs (`editor/matching_tag`, `editor/go_words`). New `vix_textops::whole_word_matches` and `vix_tags::matching_tag_in`.
- Docs: a new **Hunk Staging and Merge Conflicts** page (`docs/git-hunks-and-conflicts`) covers moving between hunks, Stage/Unstage/Revert Hunk and each refusal message, what Vix reads as a conflict block (diff3 style is not understood), Keep Ours/Theirs/Both, the Conflicts list and finishing a merge; the Debugger page is rewritten as a reference for every breakpoint kind (line, function, instruction, data, exception), stepping, inline values, the Debug panel keys, watches and remote workspaces. Every behavior is checked against the code and tests, which each section cites. The Vim guide no longer says Vix has no embedded script runtime: it has sandboxed Rhai scripting and `vix --plugin` (T828, first slice).
- Faster Vi sentence motions and startup (T830). `(` and `)` read from the cursor to the sentence they land on instead of copying and decoding the whole buffer: `)` + `(` in an 8 MiB file of prose went from 34.7 ms to 4.8 µs, the same as in a 4 KiB one (`editor/vi_sentences` bench), and `vix_textops::sentence_starts` scans bytes without a decoded copy (about 1.7–2.3x faster); new `vix_textops::sentence_start_from` and `sentence_start_before` find one start near an offset from char iterators, giving the same starts as before. With `[im] history = "disk"`, startup no longer reads the Notes history file; it is read on the first IM use. DB workbench, OC containers, Jupyter and Cowork were measured and already cost nothing at startup (each is `None` or an empty value until first used), so they are unchanged.
- Faster **Go → Sentence → Next / Previous** (T830): they read the rope from the cursor to the sentence they land on instead of copying the whole buffer, the same starts as before; Next + Previous in an 8 MiB file of prose went from 14.2 ms to 2.0 µs (`editor/go_sentences` bench).
- Onboarding: **Help → What's New…** shows the release notes for the running version (the `[Unreleased]` section through this version's, bundled from `CHANGELOG.md` at build time) in the welcome overlay, and Vix opens it once on the first start after the version changes, remembering the last version shown as `last_seen_version` in `session.toml`; a first launch shows only the welcome screen. `vix --tutor`, the interactive tutorial and the first-launch welcome screen already existed and are unchanged (T826).
- Docs: migration and comparison pages (T827). New side-by-side pages compare Vix with [VS Code](docs/compare/vix-vs-visual-studio-code/index.md), [Neovim](docs/compare/vix-vs-neovim/index.md) and [Helix](docs/compare/vix-vs-helix/index.md); new guides cover [Atom](docs/vix-for-atom-users/index.md) (discontinued, so written for users moving off it) and [Notepad++](docs/vix-for-notepad-plus-plus-users/index.md), neither of which has a Vix keymap, so each points to the closest one; the Sublime Text, IntelliJ and Eclipse guides are rewritten. Every claim about Vix cites the test or file that checks it (the old Sublime guide said Vix has no plugin system, and that `Ctrl+P` opens a palette with `@`/`:` modes, which is `Ctrl+Shift+P`). Key tables are copied from the generated `docs/reference/keybindings-*.md` pages, and a new test in `tui/tests/keymaps_reference.rs` fails when a copied row stops matching. `docs/SUMMARY.md` now also lists the Fresh and ttt guides.
- Fixed: Eclipse `Ctrl+D`, IntelliJ (Windows) `Ctrl+Y` and ttt `Ctrl+K k` now delete the line; they were bound to an action id nothing ran. A new test checks that every built-in keymap binding runs an action `App::run_action` dispatches, and the action reference now lists the line, case and multi-cursor actions its source scan had missed. The empty Debug panel now names the real menu path (Run → Start), and Toggle Breakpoint with no saved file says so instead of showing the Git blame message.
- Tests: four new fuzz targets, run weekly by the fuzzing workflow for the same two minutes as the others, each with a few committed seed inputs under `fuzz/corpus/<target>/seed-*`: `sql_split` (the SQL edit surface's splitter, save and formatter), `edit_value` (the JSON/YAML edit surface's parser and writer), `settings_toml` (the TOML settings loader and layer merge, from a string) and `substitute` (the Ex `:s` parser, planner and applier). The `.http` parser and the JSON/YAML/TOML converters already had targets. Fixed, found by `sql_split`: saving from **Edit → Mode → SQL…** a statement that ends inside an unclosed string or `/*` comment no longer adds a `;` inside it on every save. Found by `edit_value` and recorded as a known limitation in its spec, not fixed: YAML keys that render alike (`1` and `"1"`, or two tagged or complex keys) collide on save (T831, second slice).

- Fixed: saving from the SQL edit surface (**Edit → Mode → SQL…**) no longer merges a statement that ends in a `--` comment with the next one; its `;` now goes on the next line instead of into the comment. Found by new property tests for undo/redo and `History::squash_since` (`vix-editor-core`), the literal `:s` parser and planner (`vix-find-panel`), Vi motions on `str` and rope over generated Unicode text (`vix-modal`) and the SQL statement splitter and formatter (`vix-edit-sql`) (T831, first slice).
- Security docs and tests: a threat model ([`docs/threat-model.md`](docs/threat-model.md)) takes each trust boundary in turn (workspace trust, the remote agent, language servers and debug adapters, Rhai scripts, MCP server mode, ACP agents, AI providers, database credentials, Cowork, IM, Jupyter kernels, crash reports, the HTTP client) with its assets, entry points, the code that already protects it and the risks still open, and ends with a checklist for a new feature that the pull request templates now link. A new `tui/tests/secret_scan.rs` fails `cargo test` when a tracked file holds what looks like a real private key, AWS access key id, or GitHub, Slack, Anthropic or OpenAI-style token, with no external scanner and no network; it reads about 2,200 files in under half a second (T832, first slice).
- Security: the three open risks of the T832 threat model are closed (T848). **HTTP client:** a request that uses `{{$processEnv …}}`, `{{$dotenv …}}` or `{{$aadToken}}` (directly or through a variable) is first shown masked (method, URL and which secret variables it fills, values hidden) and is sent only after `y`; nothing secret is read before that. An untrusted workspace asks every time; a trusted one asks once per `.http` file and origin per session. Requests now time out: 10 s to connect and 60 s of server silence by default, overridable per request with `# @timeout N` and `# @connection-timeout N` (seconds, or `ms`/`s`/`m`), and the FHIR client gets the same defaults. **LSP and DAP:** a message header declaring more than 64 MiB (`vix_lsp_core::frame::MAX_FRAME_BYTES`, about forty times the largest rust-analyzer reply measured on this repository) or a header longer than 8 KiB is refused before the body is buffered; the language server or debug adapter is stopped (not respawned) with a translated error in Messages.
- Fixed: five small bugs (T847). The line Vix prints after a crash is translated; changing `large_file_mb` or `read_only_paths` applies at once instead of after a restart; **Project → Subproject** finds the active file's subproject when the workspace root is a symlinked path (macOS temporary folders); the Vi command line keeps trailing blanks, so `:s/a/b  ` replaces with `b  ` as in Vim, while leading blanks and colons are ignored and `:w ` still saves; and Vi `r<CR>` splits the line, `{count}r<CR>` replacing the characters with one line break, as in Vim.
- Docs for contributors: the development setup guide (`docs/development.md`) is in the book under Contributing and now matches the repository: the pinned toolchain and real MSRV, IDE setup that matches the gate (clippy, rustfmt, default features, a separate rust-analyzer target directory), and a debugging guide (where diagnostics go, crash reports, headless reproduction with the `render_frame`/`headless_edit` examples, `rust-lldb` with full debug information); its invented `RUST_LOG` logging and `list_keybindings` example are gone. The architecture page opens with a crate-layer diagram taken from `cargo metadata`, its invalid Mermaid diagrams and nonexistent crate names are fixed, the performance guide explains how to profile with symbols (`[profile.bench]`, macOS `sample`), and the workflow guide gains code-review guidelines. A new `tui/tests/docs_crate_graph.rs` checks the diagram's arrows, layers and counts, the crate names on the architecture page and in the crate map, and every "147 `vix-*` crates" count against `cargo metadata`; it fixed the crate map's stale "124" (T836).
- Fixed: the Vi keymap's parity bugs from the T844 table now do what Vim does, each checked against `vim -u NONE`. `Ctrl-R` redoes instead of typing an `r` (no Ctrl- or Alt-held letter types itself in Vi or Spacemacs Normal mode); `u`, `Ctrl-R` and the new `g-`/`g+` (back and forward in time through the undo tree) put the cursor on the start of the change; `D`, `C`, `X`, `s`, `r{char}` and `J` are bound, with counts and `.`; leaving Insert mode steps the cursor back onto the last typed character; `V` keeps the cursor where it is; `}`/`{` stop on the empty line between paragraphs; `a"` takes the white space after the closing quote; and `/pattern<CR>` returns to the buffer in Normal mode on the first match after the cursor (T846).
- Fixed: a failed file-explorer paste reported "Paste failed: …" in English in every language; it is now translated. Contributors: a new `tui/tests/code_lints.rs` fails `cargo test` on a `println!`/`eprintln!`/`print!`/`eprint!`/`dbg!` in library code outside a counted allowlist and on an untranslated literal handed to the message drawer or status line, and pull requests on GitHub and Codeberg open with the repository's own checklist (`.github/pull_request_template.md`, `.forgejo/pull_request_template.md`) (T833).
- Fixed: the status-bar branch, the changed-file state and the change gutter show again right after startup. They had stayed empty until the first save or git action since the startup git refresh was dropped to save time; the refresh now runs on a worker thread while the first frame draws, so the UI thread pays about 20–60 µs for it instead of the 27–87 ms the three `git` runs take (fixture repo, this checkout; `startup/start_git_refresh`, `startup/git_refresh_landed` benches), and the branch appears as soon as git answers. Opening the Git panel, a save or any git action still reads git at once (T830).
- Large files: opening a file over 500 MiB always asks first, with a warning that loading it may use several times that much memory, even when `large_file_mb` is `0`; a file over 1 GiB, more than a buffer can hold, now opens read-only in the Large File Viewer straight away (with a message saying so) instead of asking (T830).
- Docs and tests: a Vim-parity table (`tui/tests/integration/vim_parity.rs`) types about a hundred key sequences into the Vi keymap on every test run and checks text, cursor, mode and register; its stock-Vim rows are also checked against an unconfigured Vim built from a pinned tag in a new `vim-parity` CI job, and each place Vix differs is a row that says so. `docs/vix-for-vim-users` is rewritten around it: stock Vim, optional Vix and external-tool behavior are kept apart, its parity table is generated from the test, and a runnable migration exercise (`tui/examples/vim-exercise`: run the test at point, `:cn` to the failure, `ciw` the argument, `n.`, an undo-tree detour, stage the fix) is walked by `tui/tests/integration/vim_exercise.rs` with the real `cargo` and `git` (T844).
- Quick Open finds every file in a large checkout. It still lists the first 5,000 files at once, then finishes the index in the background (through the workspace's authority, so SSH and container workspaces too) and updates the list as you type; the bottom line says "Indexing files…" while it runs. The index now stops at 150,000 files instead of 5,000, and the picker says when it was cut short. Matching got faster to pay for it: a keystroke over 100,000 files went from 62 ms to 9.7 ms (worst case, every file matching, loaded machine; `palette/quick_open` bench). Adding or removing a workspace folder cancels an index still being built (T845).
- Fixed: Vi/Spacemacs (modal engine) operator ranges, words, graphemes and columns match Vim. `$x` and `9x` delete the line's last character, `x` takes a letter together with its combining accent, and `x` on an empty line leaves the register alone; `w`/`b`/`e`/`dw` treat an identifier, a punctuation run and white space as separate words (`dw` on `pkg::run` deletes `pkg`), `dw` on a line's last word keeps the line break, `w` past the last word rests on the last character, and `j`/`k` keep the column across a short line (`4ljj`), counting wide characters as two cells. Helix's word selections are unchanged (T838).
- Benchmarks: `cargo bench --bench startup -- open/` opens a generated 20,000-file checkout again and again, locally and through the in-process fake remote authority, and prints the time to the first editable frame and to the first Quick Open result (median, p90, min, max, samples) with the tool versions, workspace size, capabilities and load average; `VIX_BENCH_LSP=1` adds the first semantic definition and first diagnostic from `rust-analyzer`. The numbers, and where each interval starts and ends, are in the performance guide, linked from the VS Code and IntelliJ guides' startup claims (T823).
- Fixed: Vi/Spacemacs (modal engine) `.` and undo treat a change as one unit. A change that goes on into Insert mode (`ciw`, `cw`, `cc`, `i`, `a`, `o`, …) is recorded with the text typed there (Unicode, backspaces, line breaks) through `Esc`, so `.` repeats it, recomputing the word or motion where the cursor is, instead of replaying an older `dw`; one `u` undoes the whole change. An edit `.` cannot repeat (an Insert session with a cursor key, a Visual `d`/`c`) now clears `.` rather than leave an older change behind, and `cw` keeps the space after the word as in Vim (T837).
- Faster: Vi motions and operators no longer copy the whole buffer. `h`, `l`, `w`, `b`, `e`, `0`, `^`, `$`, `f`/`t`, `j`/`k`, `G`, `{`/`}` and `d`/`c`/`y` with them read the editor's rope and only the lines they cover, so a key costs the same in an 8 MiB file as in a small one: key-to-frame for `l`/`h`/`w`/`b` in an 8 MiB file went from 12.1 ms to 0.34 ms (median, `VIX_PROFILE`), and `l` + `h` from 17.6 ms to 1.5 µs (`editor/vi` benches). Results are unchanged (T843).
- Fixed: Vi Visual operators and counted put. In Visual and Visual Line mode `d`, `x`, `c` and `y` now act on the selection (Vim's inclusive range, forward or backward, a character-wise or line-wise register to match) instead of leaving the buffer unchanged, `"{a-z}` works inside Visual mode, and a count before `p`/`P` (`"a3p`) puts that many copies, undone in one step. A line-wise change (`cc`, `Vc`) now keeps an empty line to type into (T840). A put whose copies would exceed 64 MiB is refused with a warning instead of being attempted.
- Vi command line: `:cn` / `:cp` (`:cnext`, `:cprevious`, `:cNext`) step through the last task run's problems like Go → Next/Previous Error, `:cope[n]` lists them in a Task Problems view, and `:s` / `:%s` substitute literal text on the cursor's line or the whole buffer with the `g` and `c` flags as one undo step. Vim pattern syntax the literal `:s` does not support (`.`, `*`, `[`, `\(`, other ranges, other flags, …) is refused with a message before the buffer is touched (T841).
- Fixed: expand and shrink selection work without the `lsp` feature. The menu and palette now use the `edit.expand_selection` and `edit.shrink_selection` ids, which the LSP capability gate does not catch, so the offline Tree-sitter fallback runs; the `lsp.*` ids stay as aliases for saved keybindings (T842).
- Every crate now builds with its default features off, tests included: the `vix-jupyter`, `vix-git-graph` and `vix-oci` tests that drive a process declare `required-features = ["process"]`, a `vix-oci` unit test, a `vix-tui` Jupyter image test and the git half of `tui/tests/authority_search.rs` are gated on their features, and the gate checks both (`cargo check --workspace --all-targets --no-default-features`, and `cargo hack check --each-feature --all-targets` instead of `--no-dev-deps`).
- Manifests: `vix-authority` (in `vix-dap`, `vix-git`, `vix-git-graph`), `vix-project-env` (in `vix-lsp`), `vix-review` and `vix-matrix-protocol` (in `vix-tui`) are optional and enabled by the feature that uses them, so a build without that feature no longer compiles them. The ten `vix-*` crates members declared by path now come from `[workspace.dependencies]` with `default-features = false`, the unused `markdown` and `walkdir` entries are gone, and `homepage` is the website (`https://vixide.github.io/`) instead of a copy of `repository`.

## [3.0.0] - 2026-11-24

### Changed

- **License:** the Creative Commons option is now CC-BY-SA-4.0 (Attribution-ShareAlike 4.0 International), replacing CC-BY-NC-SA-4.0 (which added NonCommercial). Every one of the seven options now permits commercial use. The SPDX expression is `Apache-2.0 OR BSD-3-Clause OR MIT OR GPL-2.0-only OR GPL-3.0-only OR OGL-UK-3.0 OR CC-BY-SA-4.0` in `Cargo.toml`, the crates.io package, `CITATION.cff`, `llms.json`, `LICENSE`, `LICENSE.md` and the docs, and the full text moved from `LICENSES/cc-by-nc-sa-4.0/` to `LICENSES/cc-by-sa-4.0/` (the official text, as SPDX publishes it). Releases already published keep the license options they were published with.
- Dependencies updated, including the five major bumps from Dependabot's PR #30: `jiff` 0.2 to 1.0 (`Zoned` is now `ZonedDateTime`, `to_zoned` is `to_zoned_datetime`), `htmd` 0.5 to 0.6, `nix` 0.31 to 0.32, `qrcode` 0.14 to 0.15 and `tree-sitter-c-sharp` 0.23 to 0.24, and 20 more patch and minor updates. The `gui`, `matrix` and `fuzz` lockfiles follow. A release newer than the cargo minimum publish age (`scc` 3.9.3, `htmd` 0.6.1) is left for the next update.
- Tests no longer touch the developer's real `~/.config/vix`: every user-directory lookup (settings, session, DB history and saved queries, and the undo, history, backup, snippet, script and crash directories derived from them) goes through `vix_fileops::user_dirs`, and test builds swap it for a per-process temporary directory through the dev-only `isolated-user-dirs` feature. Normal builds are unchanged.
- The local gate (`scripts/check`) now runs against throwaway XDG config, data and state directories, so a gate run can no longer rewrite the developer's real `~/.config/vix` settings, session or history (`VIX_HERMETIC_HOME=0` opts out).
- Fixed: Org priority on a bare `* TODO` or `* DONE` headline no longer produces `* TODO[#A]` without a space, and a column summary of no numeric children no longer renders `-0`.
- Fixed: in a Git conflict, "next conflict" now moves past the conflict the cursor is in instead of finding it again, and the welcome overlay's `End` key now scrolls to the end.
- The local gate (`scripts/check`) runs its independent slow steps concurrently on separate target directories, keeps semver baselines in a persistent cache, scopes `cargo doc` and semver to the changed crates and their dependents by default (`--scope all` for the whole workspace; CI and the attestation always run the whole workspace) and `VIX_PRIVATE_TARGET=1`, test builds carry less debug information, and the gate runs tests with `cargo nextest` by default off macOS (`VIX_NEXTEST=1` opts in on macOS). The checks themselves are unchanged. See `spec/local-ci`.
- **Breaking: the workspace is now version 3.0.0.** Checked arithmetic (`spec/rust-checked-arithmetic`) rejects an invalid input instead of replacing it, which changes some public signatures. The Pomodoro timer's `work_minutes` field is now private (read it with `work_minutes()`), and `Timer::adjust_minutes` returns a `Result`: a length outside 1 to 180 minutes is refused with `TimerError::OutOfRange` instead of being clamped. The calendar panel's `move_days`, `move_months`, `move_years`, `next_month` and `prev_month` return `Result<(), MoveError>`; a span the date library refuses is `MoveError::InvalidSpan`, and a move past the calendar's limits stops there. Further signature changes of this kind will be listed here.
- **Breaking: a value that is out of range is now an error, not a nearby value.** The HTML-entity, X11-color and theme-slot pickers' `selected_entity`, `selected_reference`, `selected_color`, `selected_hex`, `selected_name` and `selected_slot` return `Option`, and the theme editor's `apply_color` returns a `Result`, when the public `selected` field is past the end. `vix-clock-panel`'s `datetime_at_offset`, `active_zone_datetime` and `Row::value` return a `Result` (`ClockError`) for an offset jiff rejects, instead of showing UTC. `vix-unit-converter-tool`'s `Converter::cycle` returns a `Result`. `vix-ai-diff`'s `Review::from_texts` returns `Result<Option<Review>, ReviewError>`. `vix-locale-model`'s `visual_order` returns a `Result` (`BidiError`). `vix-fileops`'s `unique_copy_name` returns an `Option`. `vix-format-tool` adds `PrettierError::BadTimeout` for a timeout too long to become a deadline.
- A `git blame` entry with a malformed author time or timezone is now reported as unreadable instead of dated 1970 or shown at the wrong offset.
- A snippet tabstop whose number is too large for 32 bits (`$99999999999`) is now kept as literal text instead of becoming a stop capped at 4294967295.
- In the terminal, `Ctrl` plus a digit or a non-ASCII character now sends that character instead of an arbitrary control byte (`Ctrl-1` used to send `q`).
- **Breaking: the agent refuses a file `watch` whose interval is outside 100 to 60000 ms.** It used to move the interval into that range; the request now fails with an invalid-input error.
- **Breaking: `vix-im`'s `Thread::new` returns `Option<Thread>`, and `vix-editor-core`'s `Editor::set_cursor_line` returns `bool`.** A thread range outside the file (line 0, past the last line, or an end before the start) is no longer moved into the file: `Thread::new` is `None` and the App says so (new `status.im_thread_range` message). `set_cursor_line` on a line the buffer lacks now returns `false` and leaves the cursor, where it used to jump to the last line.
- **Breaking: `vix-civil-date`'s `civil_from_days` returns `Option<(i64, i64, i64)>` and `days_from_civil` returns `Option<i64>`.** A month outside 1 to 12, a day outside 1 to 31, or a value too large for the arithmetic is `None` instead of a meaningless number or an overflow.
- **Breaking: `vix-action-catalog`'s `dispatch_scan::every_dispatchable_action_id` returns `Result<BTreeSet<String>, String>`.** It used to panic when a dispatcher file could not be read or its function had drifted from the source.
- **Breaking: `vix-edit-value`'s `Tree::to_text` returns `Result<String, serde_norway::Error>`.** A tree that cannot be written as YAML gave an empty text that the editor saved over the file; the editor now shows an error and saves nothing.
- **Breaking: `vix-acp`'s `client::slice_lines` returns `Result<String, String>`.** A `line` of `0` is an error ("line 0 is not a line: lines start at 1") instead of being read as line 1, and an agent's `fs/read_text_file` request with `line` 0 now gets that error.
- **Breaking: `vix-org`'s `clock_out` returns `None` when the end timestamp is unreadable or before the start.** It used to close the clock with a duration of `0:00`. A numeric time or age value that is not finite or does not fit 64 bits is also no longer a duration.
- **Breaking: a script that calls `set_cursor_offset(n)` with an `n` outside the buffer now gets an error.** It used to move the cursor to the nearest end. The error reads `set_cursor_offset: <n> is not an offset in 0..=<len>` and the cursor stays where it was; offsets from `0` to the buffer's length are unchanged.
- **Breaking: `vix-diff-view`'s `map_line` returns `Option<usize>`.** An inconsistent hunk table is `None` (the compare view leaves the other pane where it is), and `copy_hunk` copies nothing for a stale hunk instead of clamping its range.
- **Breaking: the Nerd Font picker's `selected_glyph` and `selected_name` return `Option`**, like the other pickers: a `selected` past the last glyph is `None`.
- **Breaking: `vix-theme-model`'s `to_json` returns a `Result`.** A theme that cannot be serialized is an error, not an empty file saved as the theme.
- **Breaking: `vix-undo-store`'s `revert_range` returns a `Result`.** A range start at the top of `usize`, or a diff range outside the lines it diffed, is `HistoryError::Range` instead of an empty block of text.

### Fixed

- **Vi `:q!` closes only the current tab.** It used to end the whole session, like Vim's `:qa!`. It now abandons the current tab's edits and closes just that tab; `:qa` quits (asking about unsaved tabs) and `:qa!` force-quits.
- **Healthcare tools keep decimals exactly as received.** A synthetic `valueQuantity.value` of `2.00` was shown as `2.0` in FHIR responses and Bundle entries; numbers now display as sent.
- **FHIR updates need a matching `id`.** An update whose body has no `id` (or a non-string one) is rejected before sending, as R4 requires. A second FHIR request while one is running is refused instead of hiding the first reply.
- **HL7 Send checks the acknowledgment belongs to the message.** The reply's `MSA-2` must equal the sent `MSH-10`; a mismatch is reported, and a commit-only `CA` says application processing is unconfirmed. The last segment now ends with `\r` before the MLLP trailer.
- **A failed run-configuration step stops what depends on it.** When one of several steps run together exited non-zero, the following stage still ran and the whole plan reported success, because the shell `wait` discarded the status. Each step's status is now kept, the failed step is named on stderr, and the dependent stage does not start.
- **The test panel keeps same-named tests from different targets apart.** Two Cargo targets that each had `tests::round_trip` (one failing, one passing) showed a single passing row. Results are now keyed by target and name, and a repeated name is shown with its target in brackets. pytest lines ending in a progress marker (`PASSED [100%]`) are now recognized too.
- **A test run that exits non-zero is reported as failed.** A compile error or aborted run with no parsed failure used to finish with an informational "0 failed" summary; it now reports "Test run failed (exit N)" as an error.
- **Branch-review comments no longer leak between similar ranges.** `main..feature/api` and `main..feature_api` shared one comment file, so one range's comments loaded into the other. Each range now has its own file (named with a hash of the exact range), and a saved file whose stored range differs is not loaded. Older review files still load when their stored range matches.
- **The VS Code migration guide and navigation spec match the editor.** The guide no longer says `Ctrl+D` incremental select is missing (it adds the next occurrence; a test now checks two presses) and describes Cowork instead of calling pair editing absent; the navigation spec says `F12` uses the language server when one handles the file and falls back to text matches.
- **DB workbench: schema compare on SQLite** no longer reads `main` under whatever schema name was typed and labels it `main`. SQLite compares only `main` (its migrations name no schema), so any other name now says so (`msg.db_compare_sqlite_main_only`, in all 15 locales) instead of silently comparing the wrong schema.
- **Editor: flags split at a chunk boundary.** A flag (two regional indicators) whose halves fell either side of a rope chunk boundary was segmented as two graphemes, so the cursor could land between them. Graphemes that run off the end of a chunk are now decided on a window that starts at the cluster, and the pre-context handed back to the segmenter ends exactly where it asks.
- **Move to Trash** reports a missing path as `NotFound` on macOS and the fallback too (they said `Other`), as Linux and the fake authority already did.
- **Org tables: Sort** (`C-c ^`) sorts the rows between the nearest horizontal rules, as in Org, and no row crosses a rule. A header above a rule was being sorted in with the body.
- **DB workbench: Show DDL on a SQLite view** now shows its `CREATE VIEW` statement instead of "no DDL"; the lookup was limited to tables.
- **Org exporters** (Markdown, HTML, LaTeX) no longer corrupt text with emphasis markers they should not read: URLs and link targets keep their slashes, the closing tag of a bold run is no longer paired with a later `/`, `=verbatim=` and `~code~` text is left literal, and, as in Org, a marker only counts at a word edge, so `and/or`, `snake_case_name` and `2*3*4` stay plain text.
- **Org: shifting a date** (`S-Up`/`S-Down` on a timestamp) no longer swallows the word after it: only a real weekday abbreviation (`Mon`..`Sun`) is rewritten, so `2026-08-05 on the 5th` keeps its `on`.
- **Modal Visual Line:** `V` then `j` now selects the buffer's final line when it has no trailing newline, and a selection of several lines that reaches that line ends at the end of the buffer instead of falling short.
- **Org: Sort Children** no longer moves the buffer's final newline into the middle of the text: a document that ended in a newline still does, with no stray blank line before the last sorted subtree.
- **AI replace and diff review** now keep the line breaks that ended the replaced text. A whole-buffer reply no longer drops the file's final newline, and a selection of whole lines no longer glues the next line onto the replacement.
- **Soft wrap** now draws word-occurrence marks and LSP diagnostic underlines, which only the no-wrap view drew. (Inlay hints still appear only without soft wrap; see the editor-core spec.)
- **The base converter no longer overflows on `i128::MIN`.** Input with a second sign inside the digits, such as `--170141183460469231731687303715884105728`, parsed to the smallest `i128` and then negated it, which panicked in debug builds and wrapped in release builds. It is now reported as out of range.
- **List navigation can no longer overflow.** Moving a highlighted row up or down, by a row or a page, or scrolling it into view now uses checked arithmetic with a declared fallback for every case (stop at the top or last row, wrap, an empty list), as `spec/rust-checked-arithmetic` requires. A selection or page size at the edge of `usize` no longer panics in debug builds or wraps in release builds. This is the first crate converted; the lints are denied for it from now on.
- **Org Capture with no templates configured no longer crashes on Up/Down.** Cycling the chooser past either end divided by the number of templates, which is zero when the list is empty. The thirteen choosers that wrap (Capture, Refile, tasks, clipboard history, macros, encodings, recent files and locations, branches, workspaces, scripts, commands, completion cycling) now share one zero-safe `wrap_up`/`wrap_down`.
- **Local History's "restore selection" restores just the selection.** When several lines in a row had all changed, restoring one of them from an earlier save brought back the whole changed block. Lines that changed one for one now come back one for one; only a block that grew or shrank is still restored whole.
- **The desktop apps open a folder given on the command line too.** `vix-egui ~/src/app` (or any of the GUIs) now works on that folder, as `vix ~/src/app` does, instead of the current directory.
- **`vix some-folder` opens that folder.** A folder on the command line used to fail with "Open failed" and leave you in the current directory. It now opens as the workspace, as in other editors: `vix .` or `vix ~/src/app`.
- **Org column view's `TIMESTAMP` skips planning lines.** `TIMESTAMP` and `TIMESTAMP_IA` showed an entry's `SCHEDULED:`, `DEADLINE:` or `CLOSED:` date; like Org, they now show the first timestamp without a keyword.
- **Org column-view blocks read `:exclude-tags ("tag")`.** Org's own list form was read as one odd tag, so nothing was excluded, and an updated block wrote it back as `"("tag")"`. The list form now works (several tags too) and is what Vix writes; the older `"tag1 tag2"` form still reads.
- **Result lists say what they are.** **LSP → Diagnostics**, **Document Symbols**, **Workspace Symbols**, **Find References** and the TODO finder all opened under the title "Go to Definition". Each now has its own title.
- **Language-server results show short paths.** When the workspace was opened through a symbolic link (on macOS, anything under `/var` or `/tmp`), diagnostics, references and symbol lists showed each file's full absolute path, which pushed the message or symbol out of view. They now show the path relative to the workspace, as other lists do.

## [2.1.0] - 2026-11-20

### Added

- **A frame profiler for real sessions.** Run `VIX_PROFILE=profile.txt vix …`, use Vix, and quit: Vix writes how long each input took to reach the screen (median, 95th and 99th percentile, maximum), how many took longer than one frame (16 ms), when the slowest happened, and how the time split between handling input, drawing and background work. Nothing is timed unless the variable is set. See [Performance](docs/performance/index.md).
- **Language servers work without configuration.** If the usual server for a language is on your `PATH` (rust-analyzer, gopls, pyright or pylsp, typescript-language-server, clangd, zls, lua-language-server, bash-language-server, taplo, yaml-language-server), Vix starts it for that language's files once you trust the workspace. Because a server like rust-analyzer runs the project's build scripts, the first file it would serve brings up the trust prompt, naming the server; a no is remembered. Your own `lsp_servers` entries replace the built-in for their extensions. The trust prompt is now always on top, even over the first-run welcome. See [Language servers](docs/language-server-protocol/index.md).
- **Crash reports, kept on your machine.** If Vix crashes it saves a report (its version, the system, the panic and a backtrace, with your home folder, user name and any quoted text taken out, and never your files' contents) and says so on the next start. **Help → Report a Crash…** shows the newest report and, if you say yes, opens a prefilled GitHub issue for you to review and submit. Nothing is sent automatically. See [Crash reports](docs/crash-reports/index.md).
- **Modelines.** Vix reads Vim modelines (`vim: set et sw=4 tw=79:`) in the first and last lines of a file, and Emacs file variables (a `-*- … -*-` line and a `Local Variables:` block). They set the buffer's indentation, soft wrap, the column **Wrap Text** fills to, and whether a save ends the file with a newline, and they win over the file's `.editorconfig`. Only those layout settings are read, so a file cannot make Vix run anything. The new `modeline_lines` setting (default 5; 0 turns it off) is how many lines at each end are searched. See [Modelines](docs/modelines/index.md).
- **Five more tutorials, and an index for the series.** [Tasks, Tests and the Terminal](docs/tutorials/11-tasks-tests-and-the-terminal/index.md), [Remote Editing](docs/tutorials/12-remote-editing/index.md), [Scripting with Rhai](docs/tutorials/13-scripting-with-rhai/index.md) (every example script run through the real engine), [AI and Agents](docs/tutorials/14-ai-and-agents/index.md) (with what each feature sends where) and [Large Files and Logs](docs/tutorials/15-large-files-and-logs/index.md). [The tutorials page](docs/tutorials/index.md) groups all fifteen into a learning path.
- **"Why Vix?" and a migration guide.** [Why Vix?](docs/why-vix/index.md) compares Vix with VS Code, Neovim, JetBrains IDEs and Sublime Text, feature by feature with footnotes, says when each of them is the better choice, and cites the measured startup and memory numbers. [Migrating from another editor](docs/migrating/index.md) maps each editor to its Vix keymap, translates the common settings from VS Code, Neovim, Vim, Emacs and Helix into `config.toml`, and covers language servers, debug adapters, snippets (VS Code snippet files mostly work as they are), themes, tasks, scripts, and what does not carry over.
- **Fuzzing in CI.** A weekly GitHub workflow (`.github/workflows/fuzz.yml`, also runnable on demand) runs every fuzz target for two minutes on nightly. A failure is a real bug, since each target asserts invariants: the job fails and uploads the crashing input. See [`spec/ci`](spec/ci/index.md).
- **A formal security policy.** [`SECURITY.md`](SECURITY.md) now sets out its scope, the supported versions, how to report a vulnerability (GitHub private vulnerability reporting, now enabled, or email), response targets with CVSS severity, coordinated disclosure (90 days by default, GitHub and RustSec advisories), safe harbor for good-faith research, and a threat model: what Vix trusts, what waits for workspace trust, and what it never trusts. It also says what is not done yet: release artifacts are checksummed with an SBOM but not signed. See [`spec/security`](spec/security/index.md).
- **Open Remote lists Kubernetes containers and WSL distributions.** When `kubectl` is installed, **File → Open Remote…** offers **Kubernetes container…**, which lists the containers of the running pods in the current namespace. When `wsl.exe` is installed, it offers **WSL distribution…**, which lists the installed distributions. Picking one fills in the prompt, so the name doesn't have to be typed. See [Remote editing](docs/remote-editing/index.md) (T718c).
- **Community home: Discussions and issue forms.** New issues on GitHub start from a bug report form (what happened, steps, expected, `vix --version`, OS and terminal, optional keymap and `vix --doctor` output) or a feature request form (the problem first), and the new-issue page links Q&A for questions, Ideas for undecided features and `SECURITY.md` for security problems. The README and the site link to [Discussions](https://github.com/vixide/vix/discussions). See [`spec/community`](spec/community/index.md) (T747).
- **Zed keymap: Alt keys.** `Alt+Up`/`Alt+Down` move the line and `Alt+.`/`Alt+,` go to the next and previous Git change, as in Zed.
- **Fresh and ttt keymaps: Alt keys.** `Alt+Up`/`Alt+Down` move the line in both; ttt's `Alt+.`/`Alt+,` switch tabs; Fresh's `Alt+Left`/`Alt+Right` go back and forward, `Alt+.` opens code actions and `Alt+/` searches the project. `Alt`+letter keeps opening menus.
- **Helix keymap: every selection at once.** With several selections (after `C` or `s`), the motions (`w`/`b`/`e`, `W`/`B`/`E`, `f`/`t`/`F`/`T`, `x`, `h`/`j`/`k`/`l`) move every one, and `d`, `c` (then typing at every cursor), `r`, `~`, `>`/`<`, `p`/`P`, `i`/`a` and `.` act on every one, as in Helix; `;` collapses them all. Each change is one undo step. `y` copies every selection into the one register, joined by newlines in buffer order, and a paste into the same number of selections puts one line back at each. See [`docs/keymaps`](docs/keymaps/index.md#helix).
- **ttt keymap: fold chords.** `Ctrl+K [` toggles a fold, `Ctrl+K 0` folds all and `Ctrl+K 9` unfolds all, as in ttt.
- **The status bar shows what you're typing.** In the Vi, Spacemacs and Helix keymaps, the mode indicator now shows a count and operator in progress (`-- NORMAL -- 2d3`), as Vim does. In the Sublime, Zed, Fresh and ttt keymaps, a pending chord shows as `C-k-` and the which-key popup lists its second keys.
- **Zed keymap: `Ctrl+K` chords.** `Ctrl+K Ctrl+L` toggles a fold, `Ctrl+K Ctrl+0`/`Ctrl+J` fold and unfold all, `Ctrl+K Ctrl+C` comments, `Ctrl+K Ctrl+S` shows the keyboard shortcuts, `Ctrl+K Ctrl+W` closes all, `Ctrl+K Ctrl+Z` toggles soft wrap, `Ctrl+K Ctrl+O` opens a path and `Ctrl+K V` opens the Markdown preview, as in Zed.
- **Cut to Line End and Select Word.** Two new editor actions, `cut_to_line_end` (cut from the cursor to the end of the line, or the line break when the cursor is already there) and `select_word` (select the word at the cursor), both in the command palette and in `keybindings.toml`. The Fresh keymap now binds them to `Ctrl+K` and `Ctrl+W`, and `Ctrl+H` to delete the word before the cursor, as in Fresh.
- **Helix keymap: counts and `.` repeat.** A number before a command repeats it, as in Helix: `3w` selects the third word (`v3w` everything through it), `2x` two lines, `5j` moves down five, `3fx` finds the third `x`, `2p` pastes twice, `u`/`U`/`>`/`<` take a count, and `10gg` goes to line 10. `.` repeats the last change on the current selection: `d`, `c` or `i`/`a` with the text you typed, `r`, `~`, `>`/`<`, and `p`/`P`; `3.` repeats it three times. See [`docs/keymaps`](docs/keymaps/index.md#helix).
- **Fresh and ttt keymaps.** **View → Keymap → Fresh** binds [Fresh](https://github.com/sinelaw/fresh)'s default keys (`Ctrl+P` Quick Open, `Ctrl+E`/`Ctrl+B` file explorer, `Ctrl+]` matching bracket, …), and **View → Keymap → ttt** binds [ttt](https://github.com/eugenioenko/ttt)'s, including its two-key `Ctrl+K …` and `Ctrl+L …` chords (`Ctrl+K P` files, `Ctrl+K S` save as, `Ctrl+L F` format). Any table-driven keymap can now have such chord prefixes. Vix now has thirteen keymaps; see [`docs/keymaps`](docs/keymaps/index.md#fresh).
- **Zed keymap.** **View → Keymap → Zed** binds Zed's default shortcuts, with `Ctrl` standing in for `Cmd`: `Ctrl+P` file finder, `Ctrl+Shift+P` command palette, `Ctrl+Shift+O` outline, `Ctrl+T` project symbols, `Ctrl+.` code actions, `Ctrl+Shift+G` Git panel, `Ctrl+B`/`Ctrl+J` docks, `Ctrl+D` select next occurrence, and more. The full list is in [`docs/reference/keybindings-zed.md`](docs/reference/keybindings-zed.md). 
- **A Helix keymap.** View → Keymap → Helix brings Helix's selection-first modal editing: in Normal mode a motion selects (`w`/`b`/`e`, `W`/`B`/`E`, `f`/`t`/`F`/`T`, `x` for lines, `%` for everything) and an action acts on the selection (`d`, `c`, `y`, `p`/`P`, `r`, `~`, `>`/`<`, `u`/`U`). `v` toggles Select mode, where motions extend; `;` collapses, `,` keeps the primary selection, `C` adds a cursor below and `s` selects regex matches. `g` goto (`gg`, `ge`, `gh`, `gl`, `gd`, `gr`, …), `mm`, a `Space` leader (`Space f` file picker, `Space s` symbols, `Space /` global search, `Space k`/`r`/`a` hover, rename, code action, `Space ?` palette) and the `:` command line (`:w`, `:q`, `:wq`, `:o`, `:write`, …) work as in Helix, with which-key hints for every prefix. Not yet: named registers, view and window modes, and the block cursor. See [`docs/keymaps`](docs/keymaps/index.md#helix) and [`docs/reference/keybindings-helix.md`](docs/reference/keybindings-helix.md).
- **Docs: Vix for Zed users.** A new [`docs/for-zed-users`](docs/for-zed-users/index.md) guide covers what carries over from Zed, what differs and where Zed still wins. It is linked from the README, the docs index and the site's "Read the guide for where you're coming from" list, which now calls the Sublime Text guide "Vix for Sublime users".
- **Every desktop GUI on crates.io.** `cargo install --locked vix-egui` (or `vix-gpui`, `vix-iced`, `vix-gtk4`, `vix-slint`, `vix-bui`, `vix-zgui`) builds that front end from source; 2.0.2 of each is published against `vix-tui` 2.0.2. The README gains a "TUI & GUI capabilities" section comparing all eight front ends, shown on each crate's crates.io page too.
- **IM: Matrix accounts (opt-in).** With the new `matrix` Cargo feature, an `[[im.accounts]]` entry with `protocol = "matrix"`, a `homeserver` and a `user` connects through `vix-matrix`, a separate helper program on `matrix-sdk` with end-to-end encryption (vodozemac) and an encrypted SQLite store, so `vix` itself gains no Matrix dependencies. Joined rooms and direct rooms become conversations; send, `/me`, Join Room and Leave Room work as for IRC. Senders are shown by user id, and messages from devices that aren't cross-signed are marked unverified. The first sign-in reads `VIX_IM_PASSWORD_<NAME>`, which goes to the helper once over its stdin; the session is then kept in the system keyring. Not yet: device verification, key backup, new direct conversations, media and single sign-on, and the helper is not in the release packages yet (T793). Both `vix-matrix` and `vix-matrix-protocol` are on crates.io (`cargo install vix-matrix`).
- **`vix-zgui`: a seventh desktop GUI, on zgui.** `cargo run --manifest-path gui/Cargo.toml --release -p vix-zgui` opens the whole Vix `App` in a native window drawn by [zgui](https://github.com/zortax/zgui) 0.1.0 (Apache-2.0; reactive, CSS-styled, wgpu-rendered). The cell grid is one zgui custom element painted on zgui's own quad and glyph pipelines, with text shaped by the window's font system (real bold and italic faces, Nerd Font and system fallback, no ligatures). Keys, IME commits, the mouse, the wheel and trackpad, the close box (unsaved-changes prompt included) and, on macOS, the native menu bar with **File → Open with System Dialog…** all work through the App's usual entry points. Experimental and built from source: `cargo install --locked vix-zgui` or `brew install vixide/tap/vix-zgui` (a formula that compiles the crates.io crate), with no prebuilt binaries. Not yet visually checked and without a screenshot smoke test, because zgui 0.1 publishes no off-screen rendering. Same five-way license as `vix-egui`. See [`gui/vix-zgui/spec`](gui/vix-zgui/spec/index.md) and [`docs/vix-zgui`](docs/vix-zgui/index.md) (T791).
- **ACP: agent terminal output, live.** A command an agent runs (after your yes) now shows its output in the Agent Plan tab and the docked plan pane, updating as it arrives, with its exit status; escape and control sequences are stripped first, and the output stays within the terminal's byte limit (T635).
- **DB workbench: cancel keeps the session.** `Ctrl+C` on PostgreSQL and MySQL now asks the server to stop the statement, so temporary tables, session settings and an open transaction survive; SQLite, and a cancel the server refuses, still reconnect, and the status line says when a transaction was lost (T774).
- **DB workbench: errors point at the problem.** A PostgreSQL error moves the editor cursor to the character it names (T775). Server notices are still dropped: sqlx does not expose them, and the spec says what it would take.
- **DB workbench: plans as a tree.** On PostgreSQL, `F6`/`F7` show the plan as a tree with each step's share of the time, the slowest steps in red and row estimates off by 10× or more in yellow (T776).
- **DB workbench: stage new rows and deletions.** On an editable table preview, `a` adds a row, `d` deletes or restores one and `u` discards a row's changes; `W` commits everything in one transaction and rolls it all back unless each statement affects exactly one row. Enum, boolean and `CHECK (… IN …)` columns offer their values with `↑`/`↓`, generated columns are read only, and `=expr` values are computed by the server (T777).
- **DB workbench: search rows on the server.** `F` on a table preview builds a `WHERE` from a column, an operator and a value and runs it on the server, so it finds rows the 200-row preview never loaded; the results stay editable (T778).
- **DB workbench: connection environments.** A saved connection can be tagged local, development, testing, staging or production, shown as a badge in the list, the editor title and confirmations. On production every write shows its SQL and asks, even inside a transaction, and `DROP` and `TRUNCATE` always ask on any connection. Pasting a `postgres://`, `mysql://` or `sqlite:` URL or a libpq `key=value` string into the connection form fills it in; a password in it is never saved (T781).
- **DB workbench: Copy for AI.** `A` copies the current result, or a table's structure with sample rows, as Markdown for pasting into an AI chat, capped at 50 rows. It is a deliberate copy by you; the built-in assistant still sees only the schema (T782).
- **MCP: share saved database connections, read-only.** Turn on **Share with MCP** for a saved connection in the DB workbench and `vix --mcp` offers it to AI agents through four new tools: `db_connections` (name, engine, environment and database; never the host, user or password), `db_tables`, `db_describe` and `db_query`. A query must be one `SELECT`, `WITH`, `EXPLAIN` (not `ANALYZE`), `SHOW` or `VALUES` statement; it runs in a read-only transaction with a 30-second timeout that is rolled back, and returns at most 100 rows. Passwords come only from the password command or the OS keyring, never a prompt; every call is logged to `mcp-db.log` next to the session file. Unshared connections stay invisible (T783).
- **DB workbench: export whole tables.** In the schema tree, `m` marks tables and `e` exports them, or the table under the cursor: CSV, JSON or NDJSON per table, or one SQL file of `INSERT`s in foreign-key order with sequences reset. Rows stream from one consistent read-only snapshot on a second connection, so a large table never sits in memory and an open transaction is not touched (T784).
- **DB workbench: schema compare.** `Ctrl+D` (or DB → Schema Compare…) compares a schema with another saved connection, PostgreSQL or SQLite, and writes a migration ordered so it runs. Destructive changes start unchecked, risky ones are flagged, and the script can be copied, saved, opened or run on the target in one transaction (T785).
- **DB workbench: run a `.sql` file.** `Ctrl+P` in the workbench, or DB → Run Buffer in Workbench, loads a file or the current buffer and runs it statement by statement. A script with psql meta-commands such as `\copy` is refused before anything runs (T786).
- **DB workbench: relations and aliases.** `R` on a table lists its outgoing and incoming foreign keys and the views that depend on it, and completion after `o.` now resolves table aliases such as `FROM orders o` (T779, T780).

### Changed

- **Coverage is measured with cargo-llvm-cov.** The advisory CI coverage job runs `bin/test-coverage` (`cargo llvm-cov`, reports in `target/llvm-cov/`) and uploads Cobertura, LCOV, JSON summary and HTML reports. `make coverage` runs the same locally. See [Coverage](docs/coverage/index.md).
- **The empty starting tab gives way to the first file you open,** instead of sitting beside it as "untitled". A tab you have typed in is kept, and so is any untitled tab once more than one is open.
- **More room for the editor, and prose wraps.** The file explorer and message drawer default to 24 and 26 columns (from 30 and 32), and Markdown and Org files soft-wrap by default (`prose_soft_wrap`, on), so paragraphs stay readable beside the docks. Code is unchanged. An existing `config.toml` keeps its own widths.
- **Minimum Rust is now 1.98** (current stable 1.100 minus two) for the terminal app, `gui/` and `matrix/`; `packaging/crates-io-vix` keeps its own floor. The repository's toolchain is pinned to 1.100.0 in `rust-toolchain.toml`, and the CI jobs that build on the floor set `RUSTUP_TOOLCHAIN` so the pin does not replace it. `[profile.dev]` keeps line tables only and no debug information for dependencies, and `make test-minimum-supported-rust-version` checks and tests on 1.98 and 1.99.
- **Move to trash on Linux and the BSDs is now Vix's own freedesktop.org Trash implementation, and `chrono` is gone from the build.** Vix already used `jiff` for dates; the only `chrono` left came from the `trash` crate's Linux backend, which needs it to write the spec's `DeletionDate`. Vix now writes the trash itself there: the home trash, or the trash at the top of the file's own mount, with each entry's `.trashinfo` claimed before the move. macOS and Windows still use the `trash` crate, with its default features off. The desktop GUIs' `chrono` comes from gpui and Slint and is unchanged. See [`crates/vix-fileops/spec`](crates/vix-fileops/spec/index.md).
- **Dark and Light meet WCAG AA contrast.** The two default themes now pass: every text color is at least 4.5:1 against its background and the cursor at least 3:1, and a test checks it. Light's syntax colors (copied from Dark, numbers were 1.2:1 on its gray) are now blue keywords, dark red strings, dark green comments and purple numbers, with a darker blue cursor; Dark's comments are a lighter green (4.4:1 → 5.3:1). Other themes, bundled or your own, are not checked and keep their colors: Vix applies any theme you choose. See [`docs/themes`](docs/themes/index.md).
- **Local CI tools evaluated.** `act` runs Vix's GitHub workflows locally only for jobs without Rust on an Apple silicon Mac: it needs an image fix under Podman, and `rustc` segfaults under qemu. Nix already passes in CI (`verify-nix`), and Dagger and Woodpecker would add a second definition of every job. None replaces `scripts/check-linux`. See [`spec/local-ci`](spec/local-ci/index.md) "Tool evaluation" (T768).
- **Makefile targets.** `make help` lists every target, each documented in its own `##` block. `make release` is now `make build`, and `make github-pages` is now `make publish-github-pages` (the script is now `bin/publish-github-pages`). New: `make check-env` prints the tools, versions and paths in use, `make lint` (and `make lint-markdown`) proofreads the Markdown through the new `scripts/lint-markdown.sh`, and `make test` also runs the new `bin/test-github-discussions`, which checks that GitHub Discussions is on (skipped without a signed-in `gh`). `make check` is still the full `scripts/check` gate.
- **Guides for users of other editors moved** from `docs/for-*-users/` to `docs/vix-for-*-users/` (for example [`docs/vix-for-vim-users`](docs/vix-for-vim-users/index.md)). The old docs addresses redirect to the new ones.
- **"Sublime Text" is now "Sublime"** in the View → Keymap menu, the docs and the site.
- **Comparisons lead with Vim and Emacs.** The feature comparison moved to `docs/compare/` (the old `/vix/comparison/` address redirects) and now compares Vix with stock Vim and Emacs first, then Helix, Zed, [Fresh](https://github.com/sinelaw/fresh) and [ttt](https://github.com/eugenioenko/ttt), with new rows for the menu bar, Jujutsu, the database workbench, the HTTP client, themes and interface languages; Micro is no longer compared. Not-built-in cells show `-` instead of `✗`, here, in the README and on the site, and the docs no longer say Vix lacks SSH remote editing (experimental since 2.0).
- **Site home page.** A new welcome and value propositions, an Install section with `brew install` and `cargo install` for all eight front ends, and a comparison table with Vim, Emacs, Neovim, Helix, VS Code, Zed, Fresh and ttt. The at-a-glance number tiles and the small headings above each section are gone.
- **Delete key: one forward delete.** The Delete key and `vix-editor`'s `delete_forward` now use the core editor's forward delete, so it works at every caret in one undo step, and undo puts the cursor (or selection) back where it was instead of after the deleted character.
- **Dependencies.** Rust patch updates in both workspaces (including BUI 0.4.1 for `vix-bui`) and the site's Lily Design System packages (`svelte-headless` 0.8.0). BUI 0.4.1 is GPL-3.0-or-later instead of GPL-2.0-or-later; `vix-bui` stays GPL-3.0-only, and `scripts/check-binary-licenses` now classifies the new id. TypeScript stays on 6 because `svelte-check` does not support 7 yet. Later: `vt100` 0.16 → 0.18 (terminal sizes are now non-zero types; a 0 size is still clamped to 1), `toml` 1.2 and fresh lockfiles; `evalexpr` stays at 11 (license).
- **Keyring 4.** Saved database passwords and AI provider API keys on macOS and Windows now go through keyring 4's `keyring-core` with the native `apple-native-keyring-store` (login Keychain) and `windows-native-keyring-store` (Credential Manager), replacing `keyring` 3. The App picks the store once at startup (`vix::use_system_keyring`); entries keep the same service and account names, so secrets saved by earlier versions are still found. Linux still uses `secret-tool`, and a build without `sql` and `ai` links no keyring crate (T790).

### Fixed

- **Switch Project shows which project is which.** The chooser listed full paths in a narrow box, so they were cut off before the project's folder name. Each row now starts with the folder name, then its location with your home folder as `~`, in a wider box.
- **Typing in a large file no longer rescans it on every keystroke.** Each edit made the next frame measure the whole buffer's widest line, for the horizontal scrollbar: a keystroke and its frame took 4.9 ms in a 500,000-line file, rising with size. A buffer of 4 MB or more now reuses the width while you type and remeasures when you pause; the same keystroke takes 1.7 ms.
- **"File is too large to open as text" no longer says "over 50 MB"** whatever the `large_file_mb` setting was.
- **A missing rust-analyzer says how to install it.** When `rust-analyzer` on your `PATH` is only rustup's proxy and the toolchain lacks the component, Vix used to restart it again and again and then report that it had crashed. It now stops at once and says to run `rustup component add rust-analyzer`; **View → LSP Status…** shows the same.
- **The desktop apps find your tools when started from the Dock.** A Vix GUI opened from the macOS Dock or Finder, or a Linux desktop launcher, got the system's minimal `PATH`, so it found no rust-analyzer, gopls, formatters or Homebrew and `mise` tools, and the built-in language servers never started. It now takes your login shell's `PATH` once at startup, as it would have in a terminal.
- **Fold arrows show with soft wrap on.** With soft wrap turned on, the ▸/▾ fold markers were missing from the gutter (only a folded line's `...` showed). They now appear on a foldable line's first row, as they do without wrap.
- **Key hints are no longer cut off.** The Git Changes panel's hint stopped at "c commit" (its refresh and close keys never showed), and the narrow list choosers (branches, stashes, worktrees, plugins and more) cut theirs too. Hints now wrap onto another row, breaking only between keys.
- **Workspace search jumps to the match itself.** Choosing a result in the Search in Workspace panel put the cursor in the wrong column when the line had accented letters, CJK characters or emoji before the match (it counted bytes, not characters), and clicking a result in the bottom dock only reached the right line. Both now land on the match's first character.
- **Status messages stay readable in a narrow terminal.** The status bar's right side kept its full width, so the file path took what was left and messages like "Saved" were cut off. Now the encoding, project environment and chat indicators make room first, and the path shortens to its file name (or goes) before the message is cut.
- **The command palette lists every menu command.** It searched a hand-picked list, so commands with only a menu item, such as **Tools › Terminal › Show/Hide Terminal**, were missing and Enter on an empty result did nothing. Every menu command is now in the palette, named by its menu path (`>terminal` finds all the terminal commands).
- **Folding with soft wrap.** With soft wrap on, folded lines still showed and the fold had no `...` marker: the wrapped renderer ignored folds. It now hides them like the unwrapped view.
- **Up and Down no longer move into a fold.** The caret could land on a hidden line inside a folded section, out of sight; it now steps over the fold.
- **Org highlighting now shows on screen.** The renderer drew syntax colors only for buffers with a Tree-sitter grammar, so the Org highlighter added the same day never ran. A render test now checks a bold headline and an underlined link.
- **The mouse wheel scrolls three lines a notch** instead of one, as in other editors.
- **File → Open starts in your project** even when the open file is outside it, and Enter on a name that matches nothing opens it as a new file instead of doing nothing.
- **File → Open is an ordinary open dialog.** It listed every file under the workspace, recursively, so in a large checkout (a Rust project's `target/`) it filled its 10,000-entry limit before reaching your files, and there was no visible way to type a path. It now opens in the current file's folder and lists one folder at a time. Type to filter it, or type a path: `docs/`, `../`, `~/` or `/` moves there as you type, and Enter on `notes/today.org` opens that file (a new one if it does not exist). Backspace on an empty filter goes up a folder, and **Ctrl+P** jumps to the command palette's file finder for the whole project. The hint line says all this.
- **Org headlines fold with Tab.** Folding needed fold ranges from a language server, which Org files never have, so Tab and **Cycle Visibility** did nothing on a headline. Tab now folds a headline's section, Shift+Tab folds or unfolds them all, and the menu's fold commands work too.
- **Org files are highlighted.** With no Tree-sitter grammar for Org, `.org` files showed as plain text. Headlines, TODO/DONE keywords and `#+` lines are now styled, and links show their description underlined with the brackets and target dimmed.
- **Scrolling with the mouse wheel keeps up.** Vix drew a whole frame after every input event, and a flick of the wheel (or moving the mouse) sends dozens, so scrolling lagged behind. It now handles every waiting event before drawing once.
- **Docs that had drifted from the code.** The configuration page listed 3 of the 14 keymaps and put custom themes in a `tui/themes/` directory that does not exist (they live in `themes/`); the keybindings page said there was no in-app editor (**Vix → Keybindings…** is one).
- **Test at Point ran no tests for a Rust test inside a module.** It ran `cargo test -- --exact NAME`, but `--exact` needs the full path, so a test in `mod tests` matched nothing. It now builds the path from the file's place in `src/` and the enclosing `mod` blocks (`tests::counts_repeated_words`).
- **Panics in current Rust were not clickable problems.** Newer Rust prints the thread id (`thread 'x' (2583) panicked at …`), which the rustc problem matcher did not recognize.
- **The demo workspace's Rust app would not build inside a Vix checkout** ("current package believes it's in a workspace"): it now declares its own workspace.
- **The AI command docs showed `"{prompt}"` in quotes.** Vix quotes the placeholders itself, and quoting them again lets the shell expand `$(…)` in the text. Every example now leaves them unquoted, with a warning.
- **Docs that had drifted:** the terminal menu path in remote editing, Tools → Tasks… (it lists only `tasks.toml`; Project → Run Task… merges discovered tasks), Tools → Run Tests, what happens when a terminal's shell exits, the Large File Viewer's over-1 GiB prompt, the Prompt Agent… label, the Ollama endpoint default, `remote_agent` covering containers, and the trust prompt for project scripts.
- **vix-zgui builds on Linux and Windows.** The GUI workflow's Linux jobs failed Clippy on an import used only on macOS, and Windows built with two versions of the `windows` crate inside `wgpu-hal` (already fixed by the GUI lock refresh). `vix-fileops` no longer warns about an unused variable on Windows (T791).
- **Release planning with `vix-zgui`.** Making `vix-zgui` publishable (T791) also made `dist` try to ship it, so `dist plan` failed on its missing WiX GUIDs. `vix-zgui`, `vix-gtk4` and `vix-bui` now opt out of `dist` explicitly; the release still ships `vix-tui`, `vix-gpui`, `vix-egui`, `vix-iced` and `vix-slint`.
- **Git panel: Discard and the smart-commit question answer again.** In the Git → Changes panel, `d` asked to discard a file's changes but `y` never discarded them, and with nothing staged `c` asked whether to stage everything but `n` or Esc could not decline: the question was drawn under the panel, so the panel took the keys. The question is now drawn over the panel and answers first (T792).
- **`scripts/check-linux` runs for real.** The first real runs (Podman on Apple Silicon) found that it never got as far as the gate: it now loads the image it builds (`--load` for buildx) and never pulls one (`--pull=never`), copies the tree into a directory it owns so tar and git accept it, limits cargo to one job per 3 GiB of the engine's memory so the linker is not OOM-killed (`VIX_LINUX_JOBS` overrides it), uses the host's `rustc` version instead of the MSRV so clippy matches the local gate, and installs `zip`. The `push` tier now passes in the container. `scripts/build-linux-packages` also works on Python older than 3.11.4, such as Debian 12's 3.11.2, which rejects `extractall(filter=)` (T765).
- **CI: release downloads retry.** The pinned cargo-deny, lychee and dist downloads from GitHub Releases now retry a failed download, and the dist drift check downloads its installer before running it, so a GitHub 504 no longer fails the job with a misleading "dist: command not found".
- **Packaging: render retries a failed download.** `scripts/packaging render` now retries a `.sha256` download that fails with a server error or a network error (the first run against a real release, 2.0.2, failed on one HTTP 504), and the winget, Scoop and AUR templates now carry 2.0.2 and its real sums (T742).
- **Windows: paths that could leave their folder.** A REST client `< file` body, a project-environment detector's `detect` entry, and a Cowork guest's path could name a file outside their folder on Windows: `\x` (a root with no drive) and `C:x` (a drive with no root) are not "absolute" there, yet joining them replaced the folder, and a Cowork path's later `C:` component did the same. They are refused now.
- **Windows: language servers and MCP get real file URIs.** Paths reached LSP and MCP clients as `file://%5C%5C%3F%5CC%3A…` (the `\\?\` form `canonicalize` returns, with escaped backslashes); they are `file:///C:/…` now, and URIs from a server turn back into the same paths as open tabs, so file-operation edits, watched-file events, document links and `resources/read` work on Windows.
- **DB workbench: SQLite paths with `?`, `#` or `%`.** A saved SQLite connection whose file path held one of these opened the wrong file or failed; the path is now percent-encoded the same way as the read-only schema connection's.
- **Nix: the flake builds again.** `nix build` stopped at the final link because it could not find the SQLite library; the flake now provides SQLite to the build.
- **ACP: agent text can no longer reach your terminal raw.** Reply text, tool-call titles, plan entries and permission prompts from an agent were shown without removing escape sequences, so an agent could have sent terminal control codes (to change the window title, move the cursor or clear the screen). They are now cleaned like agent terminal output.
- **Editor: the `delete` action deletes forward correctly.** With a selection it deletes the whole selection instead of one character of it; inside indentation it deletes one space or tab instead of the whole indent; at the end of the buffer it does nothing instead of deleting the character behind the cursor; and with several carets it deletes at every caret.
- **DB workbench: every common column type reads.** Table previews, queries, table exports and the MCP `db_query` tool no longer fail on a PostgreSQL `timestamp`, `date`, `interval`, `numeric`, `json`, `uuid`, array, `inet` or enum column, a MySQL `DATETIME`, `DECIMAL`, `TINYINT` or `JSON` column, or a SQLite column declared `BOOLEAN`, `DATE` or `DATETIME`. Values show as the server writes them: timestamps as ISO 8601, numbers exactly, JSON as JSON. Binary data that is not text shows as `\x` hex, and PostgreSQL plan trees are read as JSON again (T787).
- **Editor: Delete, Go to Line and trim on save.** `Delete` with text selected now deletes the selection instead of one character of it, and inside indentation it deletes one space instead of the whole indent. Go to Line with a column past the end of the line goes to the end of that line instead of a later one. Trim trailing whitespace on save now also trims lines that end in CRLF (T608).
- **Install docs.** The interim note about 2.0.0's missing files is gone and the Homebrew and npm commands are back, because 2.0.2 ships every channel: installers, Homebrew, npm, Linux packages and the desktop GUIs.
- **npm publishing uses trusted publishing.** Releases publish `@vixide/vix` through npm's OIDC trusted publishing, with provenance, instead of a long-lived token that expires; the token stays as a fallback until the first release publishes this way.
- **The old `vix` crate points to `vix-tui`.** A last `vix` 1.7.2 on crates.io has no editor; its README and its `vix` command say to run `cargo uninstall vix` and `cargo install vix-tui` (T644).
- **Demo scripts run again.** The VHS tapes in `docs/demos/` changed to a `demo-workspace` path that no longer exists (it moved under `tui/`), and they ran Vix with your own settings and session, so text left unsaved by an earlier run came back in the next demo. Each tape now starts Vix with a fresh, empty home directory and closes the first-run Welcome screen. A new tape, `im-share.tape`, shares a selection in IM Notes and opens its `path:line` reference (T757).
- **Docs and site describe 2.0.2 as released.** The documentation, the website and `llms.txt` no longer call 2.0 unreleased; they say the container image is built but not public yet and that `cargo binstall` is untested. The DB workbench docs now list every key, including the query log, the AI helpers, CSV import and cancel.

### Security

- **Coding agents can no longer read your secrets through Vix.** An ACP agent (Claude Code, Gemini CLI and others in the Agent panel) could ask Vix to read `.env`, private keys, `.netrc`, or files under `.git/` and `.ssh/`, which Vix's own MCP server already refused. ACP reads now refuse the same files, also when reached through a symlink.
- **A quoted `{prompt}` in `ai_command` is safe.** Vix quotes the prompt it substitutes, but a template that also quoted it (`claude -p "{prompt}"`, as the configuration guide's own example did) put Vix's quoting inside the template's double quotes, where the shell would still run a `$(…)` from the chat text. Quotes written right around `{prompt}` or `{file}` are now dropped first, and the example is fixed.
- **RUSTSEC-2026-0459 (bundled SQLite before 3.54.0) is ignored for now.** It lets a crafted SQLite database opened together with a crafted `-wal` file expose stale memory. Vix bundles the affected SQLite through the DB workbench's driver (`sqlx` 0.9.0 → `libsqlite3-sys` 0.37.0), and no `sqlx` release accepts the fixed `libsqlite3-sys` 0.39.0 yet, so `deny.toml` ignores the advisory with a dated note until one does. Until then, don't open SQLite files you don't trust in the workbench. The stale ignore for `paste` (RUSTSEC-2024-0436), which is no longer a dependency, is removed.

## [2.0.2] - 2026-11-07

### Fixed

- **Static musl release build.** dist's `x86_64-unknown-linux-musl` build ignored the static-link flags in `.cargo/config.toml`, so 2.0.1's musl archive is a dynamically linked binary that needs `/lib/ld-musl-x86_64.so.1`, and the Linux packages job stopped at its static check. The release build now passes the flags in a way dist can't override.

## [2.0.1] - 2026-11-07

### Added

- **`vix-bui`: a sixth desktop GUI, on BUI (Blender's UI as a library).** `cargo run --manifest-path gui/Cargo.toml --release -p vix-bui` opens the whole Vix `App` in a native window drawn by [BUI](https://github.com/ppmpreetham/BUI) (`blenderui` 0.4.0): its window, input and canvas painter around the unchanged `ui::draw`. Box-drawing and block characters are drawn as rectangles and every character sits on its own cell. The window draws in a real monospace font (Menlo, Consolas or DejaVu Sans Mono, or `VIX_GUI_FONT`), with real bold and italic faces and per-character fallback for Nerd Font icons and CJK, and in BUI's embedded Inter if no font is found. On macOS it also has the native menu bar, with **File → Open with System Dialog…**. Experimental and source-only: no text shaping, color emoji or IME, and BUI cannot veto the close box (use **File → Quit**). `GPL-3.0-only` (BUI is GPL-2.0-or-later; `scripts/check-binary-licenses` now classifies that license id). See [`gui/vix-bui/spec`](gui/vix-bui/spec/index.md) and [`docs/vix-bui`](docs/vix-bui/index.md).

### Fixed

- **Install docs for 2.0.0.** The README and Getting Started now say what 2.0.0 actually has: three archives and `cargo install vix-tui`. The Homebrew tap has never been populated and `@vixide/vix` has never been on npm, despite earlier docs. 2.0.1 is meant to bring those, the installer scripts, Linux packages and GUI downloads.
- **Windows on ARM release build.** The `windows-11-arm` runner has no WiX, so the MSI failed at `candle` and stopped every dist run from reaching the release. The build now installs WiX 3.14, pinned by hash.
- **`vix-bui` lint off macOS.** `open_files` is used only by the macOS file dialog and tests, so Clippy failed the advisory GUI job on Linux and Windows. Build-only.
- **Minimal release attach.** The job now waits three hours for the GitHub Release, because the full release can take longer than the old 90 minutes.
- **SQLite schema on Windows.** Reading a SQLite file's schema failed with "unable to open database file", because the URL turned `C:` into a host name.
- **macOS on ARM release build.** GitHub no longer serves the `macos-14` runner dist asks for, so the job was cancelled before its first step and `host` never ran. It now builds on `macos-latest`.
- **`vix-oci` fake engine tests.** Parallel tests could fail with `Text file busy` when one test forked while another still had its script open for writing. Test-only.
- **`vix-slint` lint.** A test tripped Clippy 1.99's new `assert_is_empty`, which failed the advisory GUI job on every platform. Test-only.
- **`vix-acp` path test on Windows.** The test used a Unix-style root, which is not absolute on Windows. Test-only.
- **npm publishing.** dist's `npm` publish job is on, so a release publishes `@vixide/vix` (needs the `NPM_TOKEN` secret); before this, dist built the npm tarball and nothing published it.
- **`release.yml` drift is caught before a tag.** A new `dist-workflow` CI job runs `dist generate --mode ci --check` with the pinned `dist`, so a hand-edited workflow fails on the push instead of on the release.
- **dist release workflow.** `release.yml` is generated by `dist` and fails its `plan` job if hand-edited; a dependency pass had bumped its `actions/checkout` pin, so the first `2.0.0` tag run failed. The file is back to dist's own output (do not edit it by hand; regenerate it with `dist generate`).
- **`scripts/release-local` and `CARGO_TARGET_DIR`.** The script looked for the built binaries under `target/` and stopped with "build produced no …" when `CARGO_TARGET_DIR` was set; it now looks under `$CARGO_TARGET_DIR` first.
- **ssh tests on Linux.** The ssh control directory in `vix-authority` and `vix-tui` tests had the same path as the scratch directory where `TMPDIR` is `/tmp`, so the 0755 scratch directory failed the control directory's privacy check and Linux CI failed. The control directory now has a `ctl-` prefix.

## [2.0.0] - 2026-11-06

This is the 2.0 release: it makes breaking changes to the library API (the `vix` command and settings files are unaffected) so later additions can be non-breaking.

### Highlights

Vix 2.0 is a feature release for people who edit code in a terminal. The `vix` command and your settings files keep working; the breaking changes are to the **library** API of the `vix-*` crates (see **Breaking** below). The full story is [What's new in Vix 2.0](docs/whats-new-2-0/index.md).

- **Remote editing** over SSH, Docker, Podman and dev containers, with Kubernetes and WSL experimental (`vix ssh://user@host/path`, **File → Open Remote…**).
- **Cowork:** real-time shared editing, encrypted peer to peer (opt-in build, `--features cowork`).
- **IM menu:** a code-aware chat with a local Notes conversation, IRC, `path:line` references and threads anchored to lines.
- **IDE features:** Local History, Search Everywhere, Refactor menu, Peek Definition, CodeLens, run configurations, and LSP and debugger depth.
- **Large File Viewer** for multi-gigabyte files, and much lighter everyday editing (a 100 MB log takes 126 MiB instead of 1.1 GiB; an idle Vix uses no CPU).
- **Local CI and release path:** gate tiers, signed gate attestation, a clean-room build and `scripts/release-local`.
- **Packaging:** a static musl build confirmed on real x86_64 Alpine, plus Alpine `.apk` and RHEL/Rocky `.rpm` packages (not yet install-tested).
- Minimum Rust for building from source is 1.97.

### Experimental in 2.0

- **Remote editing over Kubernetes and WSL.** Remote editing in containers and dev containers (Docker, Podman) is tested against real engines. Kubernetes (`k8s://`) passed the conformance suite against one local `kind` cluster only: no managed or authenticated cluster, no multi-container pod, no non-root user. WSL (`wsl://`) has only been tested against a fake engine and has never run on a real Windows host, so its argument quoting, exit status for a missing distribution and environment handling are unconfirmed (T718b). Treat both as experimental; the `nerdctl://` form and the pod and distribution pickers (T718c) are not included.
- **Alpine `.apk` and RHEL/Rocky `.rpm` packages.** They are built from the static musl binary, but the real `nfpm` output and the install tests have not run yet (T670a), and the `.apk` is unsigned.

### Changed

- **Dependency refresh.** `cargo update` for the root and `gui/` lockfiles (toml 1.2, trash 5.3, ureq 3.5.1, and others), the site's npm dependencies within their ranges, and one `actions/checkout` / `download-artifact` pin across all workflows. The minimum Rust version stays 1.97 (stable 1.99 minus two).

### Fixed

- **Flaky `confirm_evaluate_always_asks_every_run`.** The test counted the code the fake kernel had received only after sending the confirming `y`, which dispatches the run; if the kernel thread logged the run first, the count already included it and the wait for "the confirmed run" timed out. It now counts before answering. Test-only; no product change. Reproduced deterministically by delaying the count; not reproduced by 60 loops under CPU load.
- **Duplicate code-lens title.** When the server's `workspace/codeLens/refresh` arrived while a `codeLens/resolve` was in flight, the refreshed list asked for the same lens again and both replies were added, drawing a title such as `2 references | 2 references`. A resolve reply with no matching unresolved lens is now ignored. This was the cause of a one-in-many flake in `code_lenses_are_requested_resolved_refreshed_and_run_in_a_live_app`. Spec: [`vix-lsp`](crates/vix-lsp/spec/index.md).
- **musl release build (T670).** The `x86_64-unknown-linux-musl` build is now configured to link statically and without PIE (`.cargo/config.toml`), and CI checks the result with the new `scripts/check-static-binary`. The previous build was dynamically linked against `/lib/ld-musl-x86_64.so.1`, so it did not start on glibc systems and crashed on Alpine. Verified on real Alpine by the manual workflow below; the release archive itself is still to be confirmed (T670a).

### Added

- **Kubernetes against a real cluster (T718a).** `conformance::run` passes through `kubectl exec` against a real `kind` cluster (opt-in `VIX_TEST_K8S=namespace/pod/container`, test `a_real_kubernetes_container_conforms`), with no bug found in the shell authority. `ExecTransport::lost` now also recognizes the messages `kubectl` printed when recorded: a refused API connection (`The connection to the server ... was refused`), a missing container (`container X is not valid for pod P`) and an unknown context; the missing pod and namespace and unreachable-host texts were already matched, and are now covered by unit tests carrying the real text. A session cut off in flight (pod deleted, node stopped) only ends with `command terminated with exit code 137`/`143`, so it is reported lost by the next operation, not at once. New GitHub-only workflow `.github/workflows/k8s.yml` (kind via `helm/kind-action`, path-filtered to `crates/vix-authority/**`, plus manual); it has not run on a runner. Verified on one local kind cluster only; WSL (T718b) and pickers (T718c) remain. Spec: [`crates/vix-authority/spec/container`](crates/vix-authority/spec/container/index.md), [`spec/remote-editing`](spec/remote-editing/index.md).
- **Alpine `.apk` and RHEL/Rocky 8 and 9 `.rpm` (T670).** `scripts/build-linux-packages` now packages the static musl `vix-tui` as an Alpine `.apk` and as the x86_64 `.rpm` (no glibc requirement, so RHEL/Rocky 8 and 9 work); `.deb`, Arch and the GUIs stay glibc. `linux-packages.yml` install-tests them on `alpine:3` and Rocky 8/9. New `scripts/test-build-linux-packages` (stub nfpm) is in `scripts/check`. Tested with a stub nfpm only; first real release run still to confirm (T670a).
- **Alpine confirmation job for the musl build (T670).** New manual-only workflow `.github/workflows/musl-alpine-check.yml` builds `vix-tui` for `x86_64-unknown-linux-musl` on an x86_64 runner as the release does, then `scripts/check-alpine` shows `file`/`ldd`, checks the binary is static and runs it in an `alpine` container with `--version` and `--doctor`; nothing is uploaded. `scripts/test-check-alpine` (Docker-free, in the `push` tier) tests the script. The job passed on real x86_64 Alpine (binary statically linked, `vix --doctor` ran). Spec: [`spec/rust-cargo-config-toml-musl`](spec/rust-cargo-config-toml-musl/index.md).
- **Clean-room gate environment (T764).** `scripts/check` now runs without any compiler-cache wrapper by default: new `scripts/clean-room.sh` (sourced) drops `kache`/`sccache` directories from PATH, empties `RUSTC_WRAPPER`, points `RUSTDOC` at plain `rustdoc` (config `build.rustdoc` otherwise still runs the shim), removes wrapper test runners, and sets `HOST_CC=cc HOST_CXX=c++`; it prints one `==> environment:` line and reports `CARGO_TARGET_DIR` (it never changes it). `VIX_CLEAN_ROOM=0` opts out. Decision: retire wrapper caching for the gate, reject a shared target directory and `sccache`; one private target directory per concurrent gate. `scripts/test-clean-room` (in the `push` tier) proves the wrapper is stripped. The root cause inside `kache` 2.0.0-rc.3 was not reproduced or fixed. Spec: [`spec/local-ci`](spec/local-ci/index.md), [`spec/ci`](spec/ci/index.md).
- **Localized landing page (T748).** The site's home page text is translated into the editor's 15 languages (ar bn cy de en es fr ga gd hi ja pl pt ru zh) and follows the header language picker, including its first-visit detection from the browser; a string missing from a language falls back to English. Catalogs are one JSON file per language under `vixide.github.io/src/lib/i18n/locales`, English being the source, checked by `scripts/check-i18n.js` (part of `pnpm run check`). Translated: hero, install note, at-a-glance labels, audiences, FAQ, open-source section and closing call to action; other sections and pages remain English, and no native speaker has reviewed the translations. Site spec: `vixide.github.io/index.md`.
- **Local Linux and Windows coverage (T765).** New `scripts/check-linux [--tier fast|push|full] [--shell]` runs the gate (default `push`) in a Linux container from a Mac, using the `docker` CLI from Docker Desktop, Colima or OrbStack (it installs nothing and says how to install or start one). The image is built from a generated Dockerfile on the official `rust:<MSRV>-bookworm`; the repository is mounted read-only and copied into a named volume, `target/` and the cargo registry live in named volumes for fast reruns, it runs as your user (not root) with no capabilities, and it never mounts `~/.ssh` or any credentials. `VIX_CI_DRY_RUN=1` prints the commands. `scripts/test-check-linux` (in the `push` tier) tests the arguments and the generated command without Docker. A new docs page, [`docs/local-ci`](docs/local-ci/index.md), gives a Windows VM recipe, flagged as untested on real Windows hardware. Hosted Windows and macOS stay on tags and the weekly schedule. Not exercised against a running container engine when written. Spec: [`spec/local-ci`](spec/local-ci/index.md), [`spec/ci`](spec/ci/index.md).
- **Local release path (T766).** `scripts/release-local VERSION` builds the three Makefile targets, writes a `.sha256` per asset and a `SHA256SUMS`, and SSH-signs it (`SHA256SUMS.sig`, namespace `vix-release`); `--verify-dir DIR` verifies a downloaded release. It refuses without a clean tree on `main`, a valid full-tier attestation, a matching workspace version and changelog section, and the build tools. The default and `--dry-run` print the exact `gh`/`tea` commands and upload nothing; uploading needs `--publish`, a typed confirmation and a tag that already exists on both forges; the script never creates or pushes a tag (only the separate `--tag` makes a local signed one). `release.yml` stays the manual fallback. `scripts/test-release-local` is in the `push` tier. Never run for real yet. Spec: [`spec/local-ci`](spec/local-ci/index.md); how-to: [`docs/release`](docs/release/index.md).
- **Review two-pane: split panes (T665).** A review in a split editor is drawn two-pane in every pane that shows it, not only the focused one, each from its own tab's cursor and scroll; a pane narrower than 60 columns falls back to the inline diff on its own. Also fixed: the first click in a newly focused split pane was mapped against the previously focused pane's rectangle. Library/host: `App::review_panes_for` now takes a tab index and returns `PaneView`.
- **Review two-pane: wrapping (T665).** With soft wrap on (View → Soft Wrap) the two-pane review wraps long lines within their own pane and pads the shorter side, so the panes stay row-aligned; the cursor, scrolling, clicks and the wheel all count the wrapped screen lines. With soft wrap off long lines are cut as before. Library: `vix_review::{wrap_text, GUTTER, PaneRow::height, SideBySide::{row_height, row_at, last_first}}`; `SideBySide::view_start` now takes a row-height function.
- **Review two-pane: word highlights (T665).** Where the two-pane review pairs a removed line with an added one, the words that changed are drawn reversed on both sides, using the same word-level diff as Compare (`vix-diff-view`). The inline view is unchanged. Library: `vix_review::Cell::marks`.
- **Review: stage and discard single lines (T665).** **Git → Stage Review Lines** (`git.review_stage_lines`) and **Git → Discard Review Lines…** (`git.review_discard_lines`) act on the added and removed lines in the visual selection (or under the cursor) of one review hunk, by building a reduced patch the way `git add -p` edits a hunk (unselected removals become context, unselected additions are dropped, counts recomputed; mirrored for discard) and handing it to `git apply --cached` / `--reverse`. Discard asks first; a patch git rejects shows git's reason and changes nothing. A selection of lines from two hunks is refused, and so is splitting a missing-final-newline line from its partner. Library: `vix_review::{LineSelection, LineMode, SelectError}`, `Review::{select_rows, lines_patch}`. Spec: [`crates/vix-review/spec`](crates/vix-review/spec/index.md).
- **Review two-pane: mouse (T665).** In the two-pane review a left click puts the cursor on the clicked line (left half the old line, right half the new one) and the wheel scrolls the rows, carrying the cursor along when it would leave the view. Library: `vix_review::{Half, Cell::inline, SideBySide::{halves, view_start, top_for_row, inline_at}}`. Spec: [`crates/vix-review/spec`](crates/vix-review/spec/index.md).
- **Review: discard everything, and a two-pane view (T665).** **Git → Discard All Review Hunks…** (`git.review_discard_all`) undoes every text hunk of the open review in the working tree after a confirmation that names how many hunks in how many files; it is all or nothing (one `git apply --reverse`), so a hunk that no longer fits leaves the tree untouched and git's reason is shown. **Git → Review Two-Pane View** (`git.review_toggle_view`, or `v` in the review) shows the old text on the left and the new on the right, aligned per hunk, scrolling with the review and falling back to the inline diff below 60 columns. New setting `review_view` (`"inline"` or `"side_by_side"`) picks the opening view. Library: `vix_review::{SideBySide, PaneRow, PaneKind, Cell, MIN_SIDE_BY_SIDE_WIDTH}`, `Review::side_by_side`, `Review::patch_counts`. Spec: [`crates/vix-review/spec`](crates/vix-review/spec/index.md).
- **One CI entrypoint (T767).** New `scripts/ci <job>` (`scripts/ci list` names them) is the single definition of what each CI job runs: `fmt`, `clippy`, `build`, `test`, `examples`, `doc`, `reference-docs`, `man-page`, `licenses`, `check`, `feature-combos`, `docs-check`, `docs-links`, `docs-links-external`, `docs` and `verify`. The GitHub, Codeberg and GitLab files now call it and keep only forge glue (triggers and path filters from T762 are unchanged), so the three can no longer drift. `verify` fetches `refs/notes/vix-gate` and runs `scripts/attest --verify` against the pushed tip, with the allowed signers taken from a repository secret or variable (`VIX_ALLOWED_SIGNERS_DATA`), never from the pushed tree; it is advisory until `VIX_VERIFY_REQUIRED=1`. `scripts/test-ci` (part of the `push` tier and above) tests the job table, that every forge file names real jobs, and `verify` against a throwaway repository. The workflow files cannot be run locally, so the first run on each forge is the first test of that glue. Spec: [`spec/ci`](spec/ci/index.md), [`spec/local-ci`](spec/local-ci/index.md).
- **Instruction breakpoints (T617).** **Run → Instruction Breakpoint…** (`run.instruction_breakpoint`) toggles a breakpoint on the instruction at a memory reference, sent as `setInstructionBreakpoints` to adapters that report `supportsInstructionBreakpoints`; kept for later sessions of the run, not saved. Library: `vix_dap::InstructionBreakpoint`, `Dap::instruction_breakpoints`, `Dap::set_instruction_breakpoints`, `Capabilities::supports_instruction_breakpoints`. Spec: [`crates/vix-dap/spec`](crates/vix-dap/spec/index.md).
- **Data breakpoints (T617).** **Run → Data Breakpoint on Variable** (`run.data_breakpoint`) and `b` in the Debug panel send `dataBreakpointInfo` for the highlighted variable and set or clear a data breakpoint with `setDataBreakpoints` (writes, when the adapter offers that), for adapters that report `supportsDataBreakpoints`. They last for one session. Library: `vix_dap::DataBreakpoint`, `Dap::data_breakpoint_info`, `Dap::set_data_breakpoints`, `DapEvent::DataBreakpointInfo`, `Capabilities::supports_data_breakpoints`. Spec: [`crates/vix-dap/spec`](crates/vix-dap/spec/index.md).
- **Breakpoints persist across runs (T617).** Line breakpoints (with condition, hit count and log message) and function breakpoints are saved per workspace in `session.toml` (`breakpoints`, `function_breakpoints`) on exit and restored at startup, even when files are named on the command line; the next debug session sends them to the adapter. Spec: [`crates/vix-dap/spec`](crates/vix-dap/spec/index.md).
- **Detector environment variables (T667).** A `[[detector]]` in `env.toml` may carry an `env` table of extra variables for its own command only (plain strings, no expansion; names are identifiers, `LD_*`/`DYLD_*` are refused, `PATH` is allowed; one bad entry invalidates the file). The names are shown after Reload Environment. Same workspace-trust gate. Library: `vix_project_env::Runner` takes the extra environment as a fifth argument, `Detector::env`, `ProjectEnv::command_env`, `env_name_allowed`. Spec: [`crates/vix-project-env/spec`](crates/vix-project-env/spec/index.md).
- **Signed gate attestation and pre-push hook (T761).** `scripts/attest` runs `scripts/check --tier full` and, only on a pass, records a note under `refs/notes/vix-gate` bound to the tree hash of `HEAD` (tier, gate version, toolchain, OS, timing, timestamp), signed with the maintainer's SSH key via `ssh-keygen -Y sign`. `scripts/attest --verify [rev]` is a read-only check (signature against the allowed signers, tree, `full` tier, gate version) for the hook and for a forge job. `make hooks` installs `scripts/hooks/pre-push`, which refuses to push `main` or a tag without a valid attestation; `VIX_ALLOW_UNATTESTED=1` is an explicit escape for non-main branches only. Commit signing is untouched and nothing is pushed automatically. `scripts/test-attest` (part of the `push` tier and above) tests it all against a throwaway repository and key. Spec: [`spec/local-ci`](spec/local-ci/index.md).
- **Gate tiers (T760).** `scripts/check --tier fast|push|full` (default `full`, unchanged): `fast` runs fmt, clippy and tests of the crates changed since `main`; `push` adds the whole workspace, build, `cargo doc`, generated docs and man page, and `scripts/check-docs`; `full` adds feature combinations, headless examples, chaos smoke, semver, packaging and license checks. Every step prints its wall-clock time and a summary table closes the run; `fast` and `push` end in distinct `OK (tier …)` lines so they are never mistaken for a full pass. Spec: [`spec/local-ci`](spec/local-ci/index.md).
- **ACP leftovers (T635).** **AI → Resume Agent** now works after Vix restarts: the last agent command and its session id are saved per workspace in `session.toml` (`acp_agent`, `acp_session`), and the command must still be in `ai_agents`. **AI → Toggle Agent Plan Pane** (`ai.agent_plan_dock`) docks the agent's live plan and tool calls beside the editor. The agent may ask to run a command through the ACP `terminal/*` methods: each `terminal/create` opens a prompt naming the full command line and runs only on `y`, in a directory inside the workspace, as argv with no shell, with output capped (default 1 MiB) and at most 8 terminals open. Spec: [`crates/vix-acp/spec`](crates/vix-acp/spec/index.md).
- **Local-first CI and CD proposal.** New `spec/local-ci` assesses moving the
  gate's authority to the local machine (tiers, a signed attestation, slimmer
  hosted CI, a self-hosted runner spike, a local release path); `plan.md` and
  `tasks.md` gain Run T (T760-T768).
- **2.0 launch kit (T745).** A `/whats-new/` page on the website, user-facing release notes in [`docs/whats-new-2-0`](docs/whats-new-2-0/index.md), and announcement drafts in [`docs/launch/`](docs/launch/index.md) (never posted). All are labelled as not released until 2.0 ships.
- **Install-channel tooling and CI wiring (T742).** New `scripts/packaging` (`check`, part of `scripts/check`, keeps the winget, Scoop and AUR templates, the `cargo binstall` metadata and the Nix flake consistent; `render <version>` rewrites the templates from a release's `.sha256` files, adding Windows ARM when the asset exists) and `.github/workflows/packaging.yml`, which renders and verifies the templates after a release (`nix build`, `winget validate`, `makepkg`) and has publish jobs for winget-pkgs, a Scoop bucket and the AUR that do nothing unless `PACKAGING_PUBLISH` is `true` and a placeholder secret exists. Spec: [`spec/packaging`](spec/packaging/index.md). **Nothing is published and the workflow has not run**; the channels stay listed as "not yet published" until each is verified on a real machine.
- **Review follow-ups (T665).** In a branch review, **Git → Stage Review Hunk** stages the hunk under the cursor and **Discard Review Hunk…** undoes it in the working tree after a confirmation (both via `git apply`; git's reason is shown when the hunk no longer fits). `r` in **Git → Stash List…** opens the highlighted stash in a review.
- **Review leftovers (T665).** **Git → Stage All Review Hunks** (`git.review_stage_all`) stages every text hunk of the open review in one `git apply --cached`, so a stash review stages the whole stash. The review is re-diffed after any stage or discard (comments are kept). Git's `\ No newline at end of file` marker is now kept, shown in the buffer and sent back in the patch, so stage and discard work on hunks that touch a final line without a newline. Library: `Review::{full_patch, replace_diff}` and `DiffLine::no_newline`. The two-pane view is still not built.
- **Environment detector leftovers (T667).** The status bar now shows a user-defined detector's own `name` instead of `custom`; a user-level `env.toml` beside the settings file (for example `~/.config/vix/env.toml`) holds detectors for every workspace (project detectors win, and the same trust gate applies); and a detector may set `timeout_secs` (1 to 60, default 5). Library: `vix_project_env::Runner` takes the timeout, `resolve`/`resolve_with`/`needs_trust` take the user file, `ProjectEnv` gains `name` and `label()` and is `#[non_exhaustive]` (build it with `ProjectEnv::new`), `Detector` gains `timeout_secs`. Spec: [`crates/vix-project-env/spec`](crates/vix-project-env/spec/index.md).
- **User-defined environment detectors (T667).** A project can add its own environment sources in `.vix/env.toml` (`[[detector]]` with `name`, `detect` files and a `command` that prints the same JSON as `direnv export json`); the status bar shows `custom`. Detectors run project-controlled code, so they are gated by the workspace-trust decision exactly like `direnv`/`mise`. The trust prompt is now also raised for a workspace that has only an `.envrc`, a mise config or a `.vix/env.toml` detector (new `ScriptTrustPrompt::env`; new `Source::Custom`). Spec: [`crates/vix-project-env/spec`](crates/vix-project-env/spec/index.md).
- **Debugger leftovers (T617).** Run → Function Breakpoint… (`run.function_breakpoint`) toggles a function breakpoint by name, sent as `setFunctionBreakpoints` to adapters that support it; and the Debug panel now keeps expanded variables expanded across steps. Data breakpoints, instruction breakpoints and breakpoint persistence follow in their own entries.
- **ACP follow-ups (T635).** **AI → Start Agent** now asks which agent when `ai_agents` lists several (a number; empty is the first). An agent's `fs/write_text_file` may create a new file (parent directory must exist): the content arrives as a pending diff in an in-memory tab and reaches the disk only after you accept and save. **AI → Agent Plan** (`ai.agent_plan`) opens the plan and tool calls in a live read-only tab. **AI → Resume Agent** (`ai.agent_resume`) restarts the last agent and loads its previous session over `session/load` when the agent supports it, falling back to a fresh session otherwise. Trust gating is unchanged. Spec: [`crates/vix-acp/spec`](crates/vix-acp/spec/index.md).
- **On-type formatting (T624).** With the new `format_on_type = true` setting (default off; **View → Format on Type**, action `view.format_on_type`), typing a character that the language server lists in `documentOnTypeFormattingProvider` (for example `;`, `}` or Enter) sends `textDocument/onTypeFormatting` and applies the returned edits, dropping them if you typed on before the reply. New: `Lsp::request_on_type_formatting`, `Lsp::is_on_type_trigger`, `vix_lsp_core::message::on_type_formatting_params`. See `crates/vix-lsp/spec/index.md` ` On-type formatting.
- **File operations and recursive watching (T623 leftovers; [`crates/vix-lsp/spec`](crates/vix-lsp/spec/index.md#file-operations-and-watched-files-t623)).** Explorer moves (cut and paste) and directory-editor renames, creates and deletes, and explorer deletes, now ask language servers for `workspace/willRenameFiles`, `willCreateFiles` or `willDeleteFiles` edits (only for the paths a server's filters match, files and folders alike, held at most 3 seconds, applied before the file system changes), then send `didRenameFiles`, `didCreateFiles` or `didDeleteFiles`; an explorer copy sends `didCreateFiles`. Servers that register `**/*.x` file watchers now also hear (`didChangeWatchedFiles`) about created, changed and deleted files anywhere in the workspace, found by a bounded scan (at most 10 000 directory entries, 16 levels, every 3 seconds; no new dependency). Library: `vix_lsp_core::file_ops::{FileOp, FileOpItem, FileOpCaps, scan_watched, diff_snapshots}`, `Lsp::{will_file_operations, did_file_operations}`; `LspEvent::WillRenameFiles` is renamed `LspEvent::WillFileOperations`.
- **Color rewriting (T621 leftover).** **Tools → Language Server → Edit Color…** (`lsp.edit_color`) asks the language server how it can write the color under the cursor (`textDocument/colorPresentation`, sent with the server's own unrounded channel values), lists the formats, and applies the picked one's `textEdit` and `additionalTextEdits`. Library: `vix_lsp_core::document_extras::{ColorPresentation, parse_color_presentations, color_presentation_params}`, `Lsp::request_color_presentation`, `LspEvent::ColorPresentations`; `DocColor` gains `rgba` and becomes `#[non_exhaustive]`.
- **Document colors and links (T621; [`crates/vix-lsp/spec`](crates/vix-lsp/spec/index.md#document-colors-and-links-t621)).** A language server that offers `colorProvider` has its colors drawn as `■` swatches in the color itself (end-of-line virtual text, so the swatch sits after the line, not beside the color), switched by the `document_colors` setting; one that offers `documentLinkProvider` has its links opened by **Tools → Language Server → Open Link** (`lsp.open_link`, the link under the cursor or the only one on its line) or Ctrl/Cmd+click. `file:` targets open in the editor (`#L12` jumps to the line); `http(s):` and `mailto:` go to the system opener; other schemes are refused. Library: `vix_lsp_core::document_extras`, `Lsp::refresh_document_extras`, `LspEvent::{DocumentColors, DocumentLinks}` and `VirtualTextLayer::ColorSwatches`.- **File-rename and watched-file notifications (T623).** Renaming a file with **File → Rename** now first asks language servers that want it (`workspace/willRenameFiles`) for edits such as import updates, applies them, then renames the file (it waits at most 3 seconds, and a server error never blocks the rename) and sends `workspace/didRenameFiles`. Servers that register file watchers (`client/registerCapability` for `workspace/didChangeWatchedFiles`, as rust-analyzer and typescript-language-server do) are told about outside edits: open files that changed on disk plus the workspace-root `Cargo.toml`, `Cargo.lock`, `package.json`, `tsconfig.json`, `pyproject.toml`, `go.mod`, `go.sum` and `deno.json`, through the existing once-a-second change poll. New: `vix_lsp_core::file_ops`, `Lsp::{will_rename_files, did_rename_files, did_change_watched_files, watches_files}`, `LspEvent::WillRenameFiles`. Not done: explorer and directory renames, file create/delete notifications, recursive watching.
- **Agent Client Protocol client (T635, first slice).** New `vix-acp` crate speaks ACP (the protocol Zed defined for coding agents such as Gemini CLI) over the agent's stdio, and **AI → Start Agent / Prompt Agent… / Stop Agent** (`ai.agent_start`, `ai.agent_prompt`, `ai.agent_stop`) drive the first command in the new `ai_agents` setting. The agent is started **only in a trusted workspace** and never through a shell. Its replies, tool calls and plan appear in the AI chat panel. A permission request opens a prompt that denies unless you answer `y`; an edit the agent writes opens as a pending accept/reject diff and nothing reaches the disk until you save; file reads come from open (even unsaved) buffers; paths outside the workspace are refused. Not done yet: choosing between several agents, creating new files, a dedicated plan/tool-call pane, session resume. The framing is newline-delimited JSON, not LSP's `Content-Length`, so `vix-lsp-core` is not reused.
- **Inline ghost-text completion (T618).** A suggestion drawn dimmed after the cursor, from a language server (`textDocument/inlineCompletion`, so copilot-language-server works) or from an AI fill-in-the-middle prompt, chosen by the new `inline_completion = "off" | "lsp" | "ai"` setting (default `"off"`). It is requested after an idle pause once you have typed, only when nothing but blanks follows the cursor, and dropped when the buffer or cursor changes or a server reply is for an older document. Tab accepts it, Ctrl+Right accepts one word, Esc dismisses; the actions `inline_completion.trigger`, `.accept`, `.accept_word` and `.dismiss` do the same from the palette. The `"ai"` source sends the text around the cursor to your configured AI provider, so it is opt-in and obeys `ai = "off"`. New: `vix_lsp_core::inline_completion`, `vix_lsp::ghost`, `vix_ai_core::fim`, `LspEvent::InlineCompletion` and `Lsp::request_inline_completion`. Only the first line is drawn (with `…` when more follow), and soft-wrapped views draw none.
- **Project environment activation** (T667): new `vix-project-env` crate. Vix detects a project's `.venv`/`venv` (`pyvenv.cfg`), direnv (`.envrc`) or mise (`mise.toml`, `.mise.toml`, `.tool-versions`) and applies its variables to language servers, tasks/commands and the integrated terminal, with the source shown in the status bar. `direnv export json` and `mise env --json` run project-controlled code, so they run only in a workspace you trusted (the existing T132 trust decision); an untrusted workspace falls back to the file-only `.venv` source and says so. New action `project.reload_env` (Project → Reload Environment). Already-running servers keep their old environment until restarted. Custom detectors are not implemented.
- **Safe saving (T663).** Saving a file with several hard links, or one owned by another user, now writes in place instead of renaming a temp file over it, so the links and the owner survive. Every in-place save first copies the original to the recovery directory (`~/.local/state/vix/recovery`) and removes the copy once the write is flushed; a copy left behind by an interrupted save is reported at the next start. (The Restore / Diff / Discard prompt is not built yet.)

### Breaking

- **Typed Slint window errors** (T610, seventh slice): `vix-slint`'s `window::compile` and `window::create` return the `#[non_exhaustive]` `WindowError` (`Compile`, `MissingComponent`, `Create`, `Property`) instead of `String`. `Display` text is unchanged.
- **Typed MCP server errors** (T610, sixth slice): `vix_mcp_server::workspace::{resolve, read_text}` return the `#[non_exhaustive]` `WorkspaceError`, `tools::call` returns `ToolError`, and `Host::sqlite_schema` reports a `HostError` (a boxed error) instead of `String`. `Display` text is unchanged.
- **Typed database session errors** (T610, fifth slice): `vix_db::session::Session::{connect, send, restart, run}` and `vix_db::catalog::read_sqlite_schema` return the `#[non_exhaustive]` `SessionError` (`Spawn`, `Connect`, `Setup`, `NotConnected`, `Query`) instead of `String`. `Display` text is unchanged.
- **Typed REST body-file errors** (T610, fourth slice): `vix_http_client::rest::load_body_file` returns the `#[non_exhaustive]` `BodyFileError` (`Outside`, `Read`) instead of `String`. `Display` text is unchanged.
- **Typed tool errors** (T610, third slice): the small tool crates return `#[non_exhaustive]` error enums instead of `String` — `vix_base_tool::BaseError`, `vix_base64_tool::Base64Error`, `vix_url_tool::UrlError`, `vix_calculator_tool::CalcError` (also carried by `Outcome::Err`), `vix_format_tool::FormatError`, `vix_jwt_tool::JwtError`, `vix_edit_value::ParseError` (`Tree::from_text`) and `vix_script::CatalogError` (`Catalog::insert_toml`). `Display` text is unchanged.
- **Typed convert errors** (T610, second slice after T673): `vix_convert_tabular::json_to_rows` and the `convert` function of every `vix-convert-from-*-tool` crate return the new `#[non_exhaustive]` `vix_convert_tabular::ConvertError` instead of `String` (`Parse`, `NotArrayOfObjects`, `ElementNotObject`, `Render`). Its `Display` text is unchanged. Other `Result<_, String>` library functions are still to convert.
- **Multiple carets** (T622): `vix_editor_core::multicursor::CaretMove` is `#[non_exhaustive]` and gains `WordLeft`, `WordRight`, `LineStart`, `LineEnd`, `TextStart`, `Home`, `BufferStart` and `BufferEnd`. Carets now keep their add order — the primary is always the newest caret — so `add_caret_at`, `add_caret_above`, `add_caret_below` and `column_select` make the new caret primary instead of keeping the old one, and edits no longer make the lowest caret primary.
- **`EditorBehaviorSettings::auto_save`** (T628) is a `vix_settings::AutoSave` (`Off`, `Interval`, `FocusLost`) instead of a `bool`. Config files are unaffected: `auto_save = true`/`false` still load.
- **`#[non_exhaustive]`** on the public types that keep growing: `PromptKind`, `App`, `Focus`, `Capability`, `Tab`, `vix_editor::Editor`, `LspEvent`, `Settings` and its section structs, and the theme structs (`CustomTheme`, `RegionColors`, `EditorColors`, `SyntaxColors`). Outside their crate they can no longer be built with a struct literal (start from `Default::default()` and assign fields) or matched exhaustively (add a `_` arm). Adding a field or variant to them is no longer a breaking change.
- **`PromptKind::PipeSelection` and `PromptKind::InsertCommandOutput`** replace the private flag the Pipe Through Command prompts used.
- **Removed:** the deprecated empty module `vix_editor_core::editor_crossterm` (use `editor_input`), the deprecated `vix_editor_core::Editor::set_clipboard` (use `copy_to_clipboard`), and `LspEvent::Edits` / `LspEvent::LinkedRanges`, which nothing has emitted since T652 (use `Lsp::take_edit_replies`).
- **`vix_fileops::read_text_guarded`** returns a `#[non_exhaustive]` `TextFile { text, lossy }` instead of `(String, bool)`.
- **`App`'s public surface** (T674): 95 of its 114 public fields are now `pub(crate)`. The 19 that stay public are the ones the GUIs, examples and benchmarks use (`root`, `editor`, `settings`, `menu`, `palette`, `prompt`, `dialog`, `picker`, `focus`, `flags`, `layout`, `status`, `messages`, `bottom_dock`, `db`, `lsp`, `hover`, `edit_table`, `welcome`). The integration tests now compile inside the library.
- **Typed errors** (T673) in place of `Result<_, String>`: `vix_git::GitError` (`NotInstalled`, `Io`, `Failed { code, stderr }`, `InvalidArgument`) for the staging, commit, branch and stash functions; `vix_http_client::HttpError` (`UnsupportedScheme`, `InvalidRequest`, `Transport`) for `send`; and `vix_ai_core::AiError` (`Transport`, `NotJson`, `Api`, `NoContent`) for `complete` and each provider's `parse_response`. Each implements `Display` with the old message text. In Vix, a git action run without git installed now shows how to install it instead of an OS error.
- **Typed tunnel errors** (T610): `vix_db::tunnel::open` and `ssh_args` return `TunnelError` (`InvalidField`, `NoPort`, `NotInstalled`, `Spawn`, `Timeout`) instead of `String`. A missing `ssh` binary now shows a translated "ssh is not installed" message.
- **CodeLens events** (T726): `vix_lsp::LspEvent` gains `CodeLensUpdate`, `CodeLensResolved` and `CodeLensRefresh`; `Lsp` gains `refresh_code_lens`, `resolve_code_lens`, `resolves_code_lens` and `executes_command`; `vix-lsp-core` gains `parse_code_lens_list`, `parse_code_lens`, `code_lens_line`, `parse_code_lens_provider` and `parse_execute_commands`. `vix-settings` has a new flattened `language_features` group (`code_lens`). The TUI's `CodeLensMenu` chooser is gone: the lens list uses the shared `vix-choice-list` overlay.
- **LSP completion types** (T612): `vix_lsp_core::CompletionItem` is `#[non_exhaustive]` (build one with `CompletionItem::new(label, insert_text)`) and gains `range`, `additional_edits`, `filter_text`, `sort_text`, `kind` and `commit_chars`; `message::parse_completion` and `LspEvent::Completion` carry a new `CompletionList { items, is_incomplete }` instead of a `Vec<CompletionItem>`, and `LspEvent::Completion` is now sent even for an empty reply.
- **Snippet completion items** (T613): `vix_lsp_core::CompletionItem` gains `insert_text_format` (and `is_snippet()`), and `vix_snippet_tool::parse` follows the full LSP/VS Code snippet grammar — nested placeholders, `${1|a,b|}` choices, `\}`/`\\` escapes, a repeated tabstop number visited once — with a new `parse_with(body, Dialect)`/`parse_lsp` that also resolves `$NAME` variables. A snippet body's `\` and `}` must now be escaped to be literal.
- **`vix_script::DiscoveredScript`** is `#[non_exhaustive]` and gains `locales_dir` (T735); build one with `DiscoveredScript::new(stem, path)`.
- **`vix_terminal::Terminal::open` and `open_command`** take a fifth/sixth argument, `scrollback` (lines kept, clamped to `MAX_SCROLLBACK`; pass `0` for the old behavior), and `vix-terminal` now uses `vt100` 0.16 (T631). In Vix, **Tools → Terminal** run again and `Ctrl+]` now *hide* the terminal, which keeps running; **Tools → Terminal → Close Terminal** (`terminal.close`) stops it.
- **`vix_git::blame_line`** takes a fourth argument, `contents: Option<&str>`: the buffer's unsaved text to blame instead of the file on disk (T657). Pass `None` for the old behavior. `vix_git::discard` is new.
- **`vix_tasks::Task` and `vix_tasks::task::NamedTask`** gain a `matcher: Option<String>` field (T632), the task's problem matcher; struct literals must set it (`None` means the built-in matchers).
- **Debugger API** (T617): `vix_dap::Dap::start` takes `HashMap<String, Vec<SourceBreakpoint>>` instead of line numbers, plus a `StartMode` (`Launch`/`Attach`); `Dap::set_breakpoints` takes `&[SourceBreakpoint]`. `DapEvent` is `#[non_exhaustive]`, `DapEvent::Variables` is now `{ reference, variables }`, and it gains `Capabilities`, `Threads`, `Scopes` and `VariableSet`. `Frame`, `Variable` (which gains `variables_reference`) and `vix_settings::DebugAdapter` (which gains `attach`) are `#[non_exhaustive]`; build them with `Frame::new`, `Variable::new` and `DebugAdapter::new`. `App`'s `Focus` gains `Debug`, and `PromptKind` gains the Edit Breakpoint and set-variable prompts.
- **LSP hierarchy and pull diagnostics** (T619, T620): `vix_lsp::LspEvent::CallHierarchyPrepared` carries a `HierarchyItem { server, item }` (the item tagged with the language id of the server that prepared it) instead of a bare `serde_json::Value`, and `Lsp::request_incoming_calls` takes that `&HierarchyItem` instead of `(path, item)`; incoming calls now arrive as the new `LspEvent::Hierarchy { direction, locations }` instead of `LspEvent::References`. `vix_lsp_core::message::first_call_hierarchy_item` is renamed `first_hierarchy_item`. `vix_workspace_search::WorkspaceSearch` gains a `title: Option<String>` field.

### Added

- **Edit a directory as text** (T636; [`crates/vix-fileops/spec`](crates/vix-fileops/spec/index.md)): **File → Edit Directory…** (`explorer.edit_directory`, also in the palette) opens a directory as an editable buffer, one `/<id> <name>` line per entry, in the style of Emacs's wdired and Neovim's Oil. Change a name to rename it (swapping two names works), add a line to create a file (or a directory, ending in `/`), and delete a line to delete the entry. Saving shows what will change and applies it only after `y`/Enter; deletes follow `explorer_delete` (the OS trash by default), nothing is overwritten, and open buffers follow renamed files. Library: `vix_fileops::dir_edit` (`render`, `diff`, `schedule`).
- **Debugger depth** (T617; [`crates/vix-dap/spec`](crates/vix-dap/spec/index.md), [`docs/debugger`](docs/debugger/index.md)): **Run → Edit Breakpoint…** (`run.edit_breakpoint`) sets the cursor line's breakpoint condition, hit count and log message (a logpoint prints instead of stopping). **Run → Exception Breakpoints…** (`run.exception_filters`) is a checklist of the exception filters the adapter offers in `initialize`, with its defaults ticked, sent as `setExceptionBreakpoints`. **Run → Attach** (`run.attach`) sends `attach` with a new `debug_adapters.attach` table instead of `launch` (values that read as JSON numbers, booleans, objects or arrays are sent typed). The Debug panel lists the program's threads (`threads`), and **Run → Focus Debug Panel** (`run.focus_panel`) gives it the keyboard: Enter selects a thread or a frame (the editor follows the frame), expands a structured variable to any depth with lazy `variables` requests, Left collapses, and `e` sets a value with `setVariable` when the adapter supports it. Watches and Evaluate run in the selected frame, and while stopped the stopped line shows the values of the variables it mentions, on a new end-of-line virtual-text layer. Watches are now re-evaluated once per stop instead of on every event-loop tick while stopped. Library: `vix_dap::{SourceBreakpoint, Capabilities, ExceptionFilter, StartMode, Thread, Scope, auto_expand_scope}`, `Dap::{capabilities, exception_filters, set_exception_filters, select_thread, select_frame, thread_id, frame_id, variables, set_variable}`, the `vix_dap::view` tree model (`DebugView`, `Row`, `RowKind`, `Section`, `Activation`), and `VirtualTextLayer::DebugValues`.

- **Interactive rebase and cherry-pick** (T633; [`crates/vix-git/spec`](crates/vix-git/spec/index.md#interactive-rebase-and-cherry-pick-t633), [`docs/git-panel`](docs/git-panel/index.md#interactive-rebase)): **Git → Rebase → Interactive Rebase…** asks for a base and lists the commits after it, oldest first, in an overlay where `p`/`r`/`e`/`s`/`f`/`d` pick, reword (a prompt for the new message), edit, squash, fix up or drop each one and `Alt+↑`/`Alt+↓` reorder them; `Enter` runs `git rebase -i` with that list, and a leading squash or fixup is refused first. No editor opens: git gets the list through `GIT_SEQUENCE_EDITOR`, and a reworded message through an environment variable, both set on that one git process only. **Continue Rebase** and **Abort Rebase** finish or abandon a rebase stopped at an `edit` or a conflict. **Cherry-Pick…** asks for a branch and lists its commits the current branch lacks; `c` cherry-picks one. Library: `vix_git::{RebaseAction, TodoCommit, TodoItem, TodoProblem, RebasePlan, RebaseTodo, RebaseState, parse_todo, serialize_todo, check_todo, plan, rebase_commits, rebase_interactive, rebase_continue, rebase_abort, rebase_in_progress, cherry_pick_candidates, cherry_pick}`; `LogScope` gains `Pick` and is now `#[non_exhaustive]`.
- **Per-document pull diagnostics** (T619; [`crates/vix-lsp/spec`](crates/vix-lsp/spec/index.md#pull-diagnostics-t619)): a language server that offers `diagnosticProvider` is asked for each document's diagnostics (`textDocument/diagnostic`) once it is ready, after each open, and 250 ms after the last change, so pull-only servers such as Roslyn now underline problems too. Each pull sends the last report's `resultId` as `previousResultId`; an `unchanged` reply keeps the diagnostics, reports for `relatedDocuments` are merged too, and a server's `workspace/diagnostic/refresh` request re-pulls every open document (the client now declares `refreshSupport`). Library: `vix_lsp_core::message::{document_diagnostic_params, parse_diagnostic_provider, parse_document_diagnostic_report, DiagnosticReport}`.
- **Outgoing calls and type hierarchy** (T620; [`crates/vix-lsp/spec`](crates/vix-lsp/spec/index.md#call-and-type-hierarchy-t620)): **Tools → Language Server** gains Call Hierarchy (Callees), Type Hierarchy (Supertypes) and Type Hierarchy (Subtypes) (`lsp.call_hierarchy_outgoing`, `lsp.type_hierarchy_supertypes`, `lsp.type_hierarchy_subtypes`) beside Call Hierarchy (Callers). Results open in the result list titled by direction, and `Alt+D` there flips callers ⇄ callees or supertypes ⇄ subtypes without preparing again. Each prepared item remembers the server that produced it and its follow-up requests go to that server only, which lifts T123b's first-server-only limit for call hierarchy when two servers handle one file. Library: `vix_lsp::{HierarchyItem, HierarchyDirection}`, `LspEvent::{TypeHierarchyPrepared, Hierarchy}`, `Lsp::{request_prepare_type_hierarchy, request_hierarchy, request_outgoing_calls, request_supertypes, request_subtypes}` and `vix_lsp_core::message::{parse_outgoing_calls, parse_type_hierarchy_items, hierarchy_item_params}`.

- **Tree-sitter textobjects and function/class motions** (T616; [`crates/vix-editor-core/spec/textobjects`](crates/vix-editor-core/spec/textobjects/index.md)): **Edit → Select** gains Function, Class and Parameter (Inside / Around), and **Go → Function / Class** jump to the next or previous one, wrapping at the file's ends; all ten are in the palette. They work offline from bundled `textobjects.scm` queries for Rust, Python, JavaScript, TypeScript, Go, Java, C#, C, C++, shell, HTML, CSS, TOML, JSON, YAML and Markdown. Repeating a selection grows to the enclosing object, and **Shrink Selection** now works without a language server, stepping back through offline expansions and textobject selections. In the Vi and Spacemacs modal engine: `if`/`af`, `ic`/`ac`, `ia`/`aa` after an operator or in Visual mode (which also gains `i`/`a` for the existing objects, e.g. `viw`), and `]f`/`[f` (`]m`/`[m`), `]c`/`[c`, `]a`/`[a` motions, all with counts. Lookups read only a small window of the existing parse tree, so they stay fast in large buffers and never parse synchronously. Library: `vix_editor_core::textobject` (`TextObjectKind`, `TextObjectDir`, `TextObject`, `Code::{enclosing_textobjects, textobject_range, next_textobject, has_textobjects}`).

- **Multi-cursor depth** (T622; [`crates/vix-editor-core/spec`](crates/vix-editor-core/spec/index.md#multiple-carets-t622)): word, line start/end, smart Home/End and buffer start/end motions move every caret (keys, Ctrl+←/→ and the named motions, with or without Shift). New **Edit → Select → Split Selection into Lines** (`edit.split_selection_into_lines`, Helix/Kakoune `Alt-s`) and **Select Regex Matches in Selection** (`edit.select_regex_in_selection`, Kakoune/Helix `s`). The catalog actions now do what their names say: `skip_multi_cursor`/`skip_multi_cursor_back` move the newest match on to the next/previous occurrence, `remove_multi_cursor` removes only the caret added last, and `spawn_multi_cursor_select` splits the selection into lines. Copy with several carets copies every selection one per line, and a paste with one line per caret puts one line at each. Undoing a multi-caret edit is one step and returns to a single caret. Completion and snippet expansion are explicitly single-caret. Library: `Editor::{caret_count, caret_selection_texts, multi_paste, multi_cut, skip_occurrence, remove_last_caret, split_selection_into_lines, select_matches_in_selection}` and `PromptKind::SelectRegexInSelection`.
- **Problem matchers and next-error over task output** (T632; [`crates/vix-tasks/spec`](crates/vix-tasks/spec/index.md#problem-matchers-and-next-error-t632), [`docs/tasks`](docs/tasks/index.md#problems-in-task-output)): the output of a task, a Project menu command, Tools → Test or Run Command is read for compiler errors, lint findings and failing tests (rustc/cargo, gcc/clang, tsc, eslint, Python tracebacks and pytest, Go), including multi-line forms such as rustc's header-then-` --> ` block. **Go → Next Error** / **Previous Error** (`go.next_error`, `go.prev_error`) open each problem in turn, wrapping around; the Problems list (Tools → Language Server → Diagnostics…) shows them after the language servers' diagnostics; the open file shows them inline on a new end-of-line layer under the `inline_diagnostics` setting; and a click on a rustc arrow or Python frame line in the bottom dock jumps to it. A `tasks.toml` task can choose a matcher, turn matching off, or give its own regular expression with `matcher = "…"`. Paths resolve against the folder the command ran in, and a file is opened only when you go to it. Library: new `vix_tasks::matcher` (`MatcherSpec`, `Builtin`, `Scanner`, `Problem`, `ProblemList`, `scan`, `locate`, `resolve_path`) and `VirtualTextLayer::TaskProblems`.

- **Terminal-to-editor bridge** (T666; [`crates/vix-terminal/spec`](crates/vix-terminal/spec/index.md)): Ctrl+click a `path:line[:col]` in terminal output (or scrollback) to open it, resolved against the shell's working directory, which Vix follows through OSC 7; rustc, Python, gcc, tsc, eslint and Go locations use the task dock's problem-matcher parser (T632). New **Tools → Terminal** items: Send Selection to Terminal (`terminal.send_selection`, the selection or current line, opening a terminal if none), Restart Terminal (`terminal.restart`, in place, keeping the transcript) and Toggle Terminal Key Capture (`terminal.toggle_capture`, also `Ctrl+\`; with capture off Ctrl/Alt chords reach the editor and the title says `editor keys`). A shell that exits no longer closes its tab: it is marked `exited`, Enter restarts it and any other key closes it. Library: `vix_terminal::{Osc7Scanner, paste_bytes, word_in}` and `Terminal::{cwd, restart, send_text, row_text, word_at, capture, set_capture, take_exit_notice}`, `Tabs::iter_mut`.
- **Terminal scrollback and multiple terminals** (T631; [`crates/vix-terminal/spec`](crates/vix-terminal/spec/index.md)): **Tools → Terminal** is a submenu — Show/Hide Terminal, New Terminal, Next/Previous Terminal, Copy Terminal Text and Close Terminal (`tools.terminal`, `terminal.new`, `terminal.next`, `terminal.prev`, `terminal.copy`, `terminal.close`). Several shells open as numbered tabs in the terminal overlay; `Ctrl+PgUp`/`Ctrl+PgDn` switch, and hidden terminals keep running. Each keeps a bounded scrollback (new `terminal_scrollback` setting, default 2000 lines, at most 50 000): `Shift+PgUp`/`Shift+PgDn` page it, `Shift+Home`/`Shift+End` jump to its top or back to the live screen, the mouse wheel scrolls it, and typing returns to the live screen. A left drag selects text and copies it on release; programs that ask for the mouse (`htop`, `tmux`, `vim` with `mouse=a`) get clicks, drags and the wheel in the encoding they asked for (SGR, UTF-8 or legacy; Shift selects in Vix instead). In a remote workspace every tab is its own remote shell (T716). A Cowork share (T697) stays on the tab that was active when the host confirmed it, marked in the tab strip; switching tabs never changes what guests see, and the host's scrolling is not shared. Library: `vix_terminal::{Tabs, Selection, encode_mouse, scroll_parser, clamp_scrollback, DEFAULT_SCROLLBACK, MAX_SCROLLBACK}` and `Terminal::{scroll_by, scroll_to_bottom, scroll_offset, live_screen, selection, set_selection, copy_text, wants_mouse, send_mouse}`.

- **Terminal protocol polish** (T628): each frame is drawn inside a synchronized update (DEC mode 2026), so a large redraw never shows half-painted. Vix asks for focus reports: returning to the terminal reloads files changed on disk at once, and the new `auto_save = "focus_lost"` mode saves every dirty buffer when the terminal loses focus (`auto_save` is now `"off"`, `"interval"` or `"focus_lost"`; an old `true`/`false` still loads). Colors now fall back on terminals without truecolor: the depth is decided from `COLORTERM`, `TERM` and `TERM_PROGRAM` (Terminal.app gets 256 colors, the Linux console 16), with no startup terminal query, every frame is downsampled to it, and `vix --doctor` reports it. URLs in the markdown preview and in notifications are OSC 8 hyperlinks. Library: `vix_theme::color_depth` (`ColorDepth`, `TermEnv`, `detect`, `downsample`, `downsample_buffer`), `vix_settings::AutoSave`, `vix::term_caps`, and `App::{terminal_caps, on_focus_gained, on_focus_lost}`.
- **Picker preview pane, query history and Resume Last Picker** (T630; [`crates/vix-palette/spec`](crates/vix-palette/spec/index.md#preview-pane-t630)): on a screen at least 100 columns wide, the file finder, `@`/`@@` symbols and Find In Workspace show the highlighted result's file beside the list, a numbered window around its line with that line highlighted. The preview reads at most 256 KiB of a file (an open buffer previews its unsaved text from the rope), skips binary files, and is skipped under a remote authority. **Up**/**Down** on an empty palette input recall accepted queries. **Tools → Resume Last Picker** (`palette.resume`) reopens the palette or workspace search that closed last with its mode, query and selection. Library: `vix_palette::{Preview, preview_from_bytes, preview_from_lines, QueryHistory, PaletteMemory, Mode::prefix}` and the `MIN_PREVIEW_WIDTH`/`PREVIEW_BYTES`/`PREVIEW_RADIUS`/`HISTORY_CAP` constants.
- **Git stash list and worktrees** (T634; [`crates/vix-git/spec`](crates/vix-git/spec/index.md#stash-list-and-worktrees-t634), [`docs/git-panel`](docs/git-panel/index.md#stash-list)): **Git → Stash List…** lists every stash to show its diff in a read-only tab (`Enter`), apply (`a`), pop (`p`) or drop (`d`, after a confirmation). The new **Git → Worktree** submenu adds a worktree on a new branch (**Add…**), lists them and switches the workspace to one through the project-switch path, so each worktree restores its own session (**List…**), and removes one after a confirmation (**Remove…**). In a remote workspace they run on the remote host. Library: `vix_git::{StashEntry, parse_stash_list, stash_ref, stash_list, stash_apply, stash_pop_at, stash_drop, stash_show, Worktree, Checkout, parse_worktree_list, worktree_list, worktree_add, worktree_remove}`.
- **Undo tree** (T638; [`docs/undo-tree`](docs/undo-tree/index.md)): **Edit → Undo Tree…** (`edit.undo_tree`, also in the command palette) draws the active buffer's undo tree as an ASCII graph, one row per state with its number and time, each branch in its own column. Moving the selection shows that state in the buffer live; `Enter` keeps it, `Esc` puts back the starting text, cursor, selection and modified flag. It refuses a Cowork shared buffer, where local undo is off. While it is open, auto-save, hot-exit backups and reload-on-change wait, and quitting restores the starting state first. Library: new crate `vix-undo-tree-panel` (`TreeNode`, `Row`, `layout`, `Panel`); `vix_editor_core::history::History` is `Clone` and gains `nodes()` (a new `#[non_exhaustive]` `UndoNode` with `seq`, `parent`, `children`, `timestamp`), `current()`, `path_to()` and `select_redo_branch()`; `Code::select_redo_branch` and `Editor::goto_undo_state` are new. Undo states now record their time; undo files written before this load with no times.
- **Incremental LSP sync and ranged semantic tokens** (T615; [`crates/vix-lsp/spec`](crates/vix-lsp/spec/index.md#document-sync)): a language server that asks for incremental sync (`textDocumentSync.change` 2) now gets one ranged `didChange` per edit instead of the whole buffer, in its negotiated position encoding; other servers still get the full text. Semantic tokens are requested for the lines around the view with `semanticTokens/range` when the server offers it (again when the view scrolls away), else as a `full/delta` against the last result, and are debounced (150 ms) while typing; a reply for an older version of the document is dropped. Library: new `vix_lsp_core::sync` (`SyncKind`, `ContentChange`, `diff`, `apply`, `position_at`, `offset_at`) and `message::{did_change_incremental_params, semantic_tokens_range_params, semantic_tokens_delta_params, parse_semantic_tokens_support, parse_semantic_tokens_reply, apply_semantic_tokens_edits, decode_semantic_tokens}`; `Lsp::request_semantic_tokens` takes the visible range (`Option<Range>`), and `Lsp::semantic_tokens_ranged` is new.
- **Hot exit** (T629): unsaved buffers, untitled ones included, are backed up to `<config>/backup/` while Vix is idle and on quit, so a crash or a closed terminal no longer loses typed text. Opening a file that has a backup asks whether to recover it (`r`), show the difference from the file (`d`), discard it (`x`) or decide later; untitled buffers are offered back when the workspace next starts. Nothing is applied without asking, a clean save deletes the backup, and only buffers that changed since their last backup are written (large ones at most once a minute). Remote-workspace buffers are backed up locally, keyed by their remote name. Turn it off with `hot_exit = false`.
- **Jupyter: Org babel evaluation, images and trust settings** (T734e–T734h; [`docs/jupyter`](docs/jupyter/index.md), [`spec/jupyter`](spec/jupyter/index.md)), in a build with the opt-in `jupyter` feature. `C-c C-c` (or **Run → Jupyter → Run**) in an Org source block runs it in its language's kernel and writes a `#+RESULTS:` block under it in Org's format, as one undo step, honoring `:results value`/`output` and `replace`/`append`/`silent`, `:file` and `:eval no`/`never`/`query`; **Clear Results** in the block removes it. Kernel images (`image/png`, `image/jpeg`) open in an image tab, or for an Org block are saved to `:file` (or `<org-file>-images/<hash>.png`) and linked; an image over 16 MB, 16,384 pixels on a side or 16 megapixels, or not the type it claims, is refused before decoding, and a `:file` outside the Org file's folder is refused. New `jupyter_confirm_evaluate` setting (`"untrusted"` by default, `"always"`, `"never"`); the Org-block confirmation now offers `a`, "always in this workspace", remembered in the session file (new `WorkspaceSession::jupyter_trusted`); a block in a file outside the workspace always asks; a kernelspec inside the workspace (such as its `.venv`) is used only once the workspace is trusted. New `vix_jupyter_core::{babel, image}`, `org::results_append_edit`, `kernelspec::gate_project_dirs` and `vix_jupyter::PrivateDir`. `jupyter` adds 0.88 MiB (+3.5%) to a stripped release `vix`; it stays out of `full` for now (the recommendation is recorded in `spec/jupyter`).
- **Jupyter kernels in the editor, opt-in** (T734c, T734d; [`docs/jupyter`](docs/jupyter/index.md), [`spec/jupyter`](spec/jupyter/index.md)): in a build with the `jupyter` feature (`cargo install vix-tui --features jupyter`; not in `default` or `full`), the new **Run → Jupyter** submenu and `>jupyter` palette entries start a Jupyter kernel from an installed kernelspec (a picker shows each one's name, language and exact command) and run code in it: **Run** (`Ctrl+Shift+Enter`) sends the selection, else the Org source block at the cursor, else the `# %%` cell (the language's comment followed by `%%`), else the current line; **Run and Advance** then moves past it. Output streams into the bottom dock as plain text without ANSI colors, errors with their tracebacks, and the last result's first line shows at the end of the line that ran (**Clear Results** removes it); images are covered by the entry above. **Interrupt**, **Restart** and **Shut Down Kernel**, and a status-bar segment with the kernel's state and execution count. One kernel per language per workspace; the new `[jupyter_kernels]` setting names the kernelspec for a language. Kernels start only on an explicit action, never for a remote workspace, and the first run of each Org block asks first in an untrusted workspace. New `Capability::Jupyter`, `vix_jupyter_core::cell` and `ConfirmKind::JupyterRunBlock`. Org `#+RESULTS:`, images and the trust settings are in the entry above (T734e–T734g).
- **Measured startup and memory vs other editors** (T744; [`docs/performance`](docs/performance/index.md#startup-and-memory-vs-other-editors-t744)): new `scripts/bench-editors` (Python standard library, installs nothing) opens a 10,000-line Rust file and a 100 MB log in Vix and every other terminal editor it finds (Vim, Neovim, Helix, Emacs, micro, nano, mg, Kakoune), each with its configuration disabled and a throwaway `HOME`, in a pseudo-terminal that answers terminal queries, and reports time to first screen, memory of the whole process tree and idle CPU as median and min–max. Measured on an Apple M4 Max: Vix shows the 10k-line file in 41 ms using 34 MiB (behind nano, Vim and Neovim; level with micro; ahead of Emacs and Helix), and the 100 MB file in 99 ms but holding 1.1 GiB, the most of the eight editors. All results are published, including where Vix is behind; the README FAQ quotes them.
- **Jupyter kernel protocol and transport, not yet in the editor** (T734a, T734b; [`spec/jupyter`](spec/jupyter/index.md)): two new library crates for the coming Jupyter kernel REPL. `vix-jupyter-core` is pure: the Jupyter wire protocol (v5.3) with HMAC-SHA256 signing, size caps and constant-time signature checks before any JSON is parsed, typed messages, the connection file, `kernel.json` parsing and Jupyter's kernelspec search path, the output and MIME model, ANSI stripping for tracebacks, and the Org `#+RESULTS:` formatter. `vix-jupyter` finds installed kernelspecs and, behind its `process` feature, launches a kernel with a fresh random key kept only in a `0600` connection file in a private `0700` directory (Unix sockets on Unix, `127.0.0.1` TCP on Windows) and talks to it from a worker thread through the pure-Rust `zeromq` crate: `KernelHandle::{launch, connect, execute, interrupt, restart, shutdown, events}` and `KernelEvent`. Every received message's signature is checked, and failures are dropped. Tested against an in-process fake kernel and, opt-in (`VIX_JUPYTER_PYTHON`), a real ipykernel; a `jupyter_wire` fuzz target covers the codec. New build feature `jupyter`, not in `default` or `full`; no menu or action uses it yet (T734c). New dependencies: `zeromq` and `hmac`.
- **Large File Viewer** (T733; [`crates/vix-large-file/spec`](crates/vix-large-file/spec/index.md)): **File → Open in Large File Viewer…** (`file.open_large`, also in the palette) views a multi-gigabyte file read-only without loading it. It reads only the lines on screen with positioned reads (no memory map, no `unsafe`), builds a sparse line index (every 1,024th line) on a background thread, and goes to a line, a percentage or a byte offset, searches forward and backward through the file in the background with progress and Esc to cancel, copies selected lines (up to 16 MiB), and shows the byte offset, position, line number, and indexing progress. Invalid UTF-8, CRLF endings and very long lines (horizontal scroll) display safely. The T571 size-limit confirmation now offers **v** to view the file instead of loading it, and a file over the 1 GiB buffer ceiling, which used to be refused, now offers the viewer. Local files only. On an Apple M4 Max, a 4 GiB log shows its first screen in 0.2 ms, jumps to its end in 0.1 ms, is fully indexed in 0.5 s and searched end to end in 0.3 s, at under 5 MB peak memory (warm cache; see [`docs/performance`](docs/performance/index.md#large-file-viewer-t733), reproduced by `scripts/bench-large-file`). New crate `vix-large-file`. Editing a large file is out of scope.
- **Install-channel templates, not yet published** (T742, T743; [`packaging/`](packaging/index.md)): a Nix flake (`flake.nix`, for `nix run github:vixide/vix`), `cargo binstall` metadata in `tui/Cargo.toml` matching dist's real release asset names, a container image (`docker/Dockerfile`: a multi-stage build that runs `vix` as a non-root user on the demo workspace, plus a `container.yml` workflow that pushes `ghcr.io/vixide/vix` on a release tag only), winget manifests, a Scoop manifest, an AUR `vix-tui-bin` PKGBUILD and the mise commands. None of these channels is published yet; the getting-started page lists them under "Not yet published / unverified", and `packaging/index.md` gives the steps to verify and submit each one.
- **AI optional** (T730): the new `ai` setting (`"on"` by default) turns AI off with `ai = "off"`, no rebuild needed. The AI menu and every AI command-palette entry are hidden, and every AI request is refused with a translated *"AI is off"* warning: the AI menu's actions reached by a key binding or script, the chat panel, the Git panel's generated commit message and the DB workbench assistant. The shared spawn path refuses as well, so neither the `ai_command` CLI nor an HTTP provider is ever started. Any value other than `"on"` counts as off. Library: `Settings::ai`/`ai_enabled`, `vix_menu::{menus_without_ai, is_ai_action}`, `Menu::ai_hidden`/`Menu::defs`, `App::action_listed`; `vix::ui::{menu_title_x, menu_title_width, menu_dropdown_rect, menu_dropdown_rect_for}` now take the menu list (`app.menu.defs()`) as their first argument.
- **MCP server mode** (T731; [`spec/mcp-server`](spec/mcp-server/index.md)): `vix --mcp [DIR]` serves the Model Context Protocol (2025-06-18) over stdio so an AI agent can read a workspace as Vix sees it, without opening the editor. Six read-only tools — `list_open_buffers` (from the saved session), `read_buffer`, `document_symbols` and `outline` (Vix's offline symbol scan, Markdown headings, Org headlines), `diagnostics` (merge-conflict blocks; no language server in this mode) and `db_schema` (SQLite files in the workspace, opened read-only) — plus the open buffers as `file://` resources. Paths are confined to the workspace root after resolving symbolic links, secret files (`.env`, keys, `.git/`, …) are refused, and the mode writes nothing (it does not even load `config.toml`). New crate `vix-mcp-server`; `vix_session::Session::load_existing` and `vix_db::catalog::read_sqlite_schema`. See `docs/mcp-server/index.md`.
- **LSP status and progress** (T732): language-server `$/progress` tasks (indexing, building) now show in the status bar until the server reports them ended, tracked per server and token. **View → LSP Status…** (`lsp.status`) lists every configured server live — name, state (not started / starting / running / failed), command, root, extensions, open files, in-flight progress, advertised capabilities and last error — and `r` restarts the highlighted one. New `vix_lsp::{ServerStatus, ServerState, ServerError}`, `Lsp::statuses`, `Lsp::progress_line`, `Lsp::restart_language`, and `vix_lsp_core::message::{parse_progress_update, parse_capability_names}`.
- **Worldwide spec** (`spec/worldwide`): Vix targets the whole world, not just the US or UK; standards, protocols, conventions and locales must give equitable capabilities to every country, region and federation.
- **IDE-parity features** (T720–T727; [`spec/ide-parity`](spec/ide-parity/index.md)): **Local History** (a snapshot on every save, labels, diff, restore a file or a range; `local_history_keep` setting; in `vix-undo-store`), **Search Everywhere** (one palette box over files, commands and symbols), a **Refactor…** menu and **Organize Imports** over LSP `codeAction`, **Code Cleanup**, named **run configurations** in `.vix/run.toml` (before-launch steps, compounds; in `vix-tasks`), **Peek Definition**, **CodeLens** (T726: lenses drawn as dimmed virtual rows above their lines in `vix-editor-core`, with soft wrap and folds; refreshed on open, 500 ms after edits, on save and on `workspace/codeLens/refresh`; unresolved lenses resolved when they scroll into view; **Run Code Lens on Line** (`lsp.code_lens_run`) runs the cursor line's lens or offers a choice, sending advertised commands as `workspace/executeCommand` and mapping rust-analyzer's `runSingle`/`showReferences` to Vix's command runner and references list; local **Run test** lenses from `vix-tasks` test-at-point where the server has none; `code_lens` setting and **View → Editor → Code Lens**), and **postfix completion** (`expr.if` + Tab; in `vix-snippets`). Each is on a menu and in the command palette. New crate `vix-choice-list` is the shared pick-one overlay.
- **Todo Tree** (T682): **Tools → Todo Tree** groups the project's `TODO`/`FIXME`/`HACK`/`XXX`/`BUG`/`NOTE` comments under foldable headers, by tag or by file (`g`), and jumps to the one you pick. The pure model is the new `vix-todo-tree` crate; the flat **TODO Finder** shares its scan.
- **Format with your own Prettier** (T683): list languages in the new `prettier_languages` setting (`typescript`, `css`, `markdown`, …) and **Format Document** and format-on-save run `prettier --stdin-filepath` for them, honoring `.prettierrc*` and `.prettierignore`. It uses the project's `node_modules/.bin/prettier` (trusted workspaces only) or one on `PATH`, times out after 10 seconds, and shows a translated hint when Prettier is missing. Vix never bundles Node. See `docs/prettier/index.md`.
- **FHIR client** (T684): **Tools → FHIR Request** sends a FHIR read, search, create, update, delete, history or capabilities request (`Accept: application/fhir+json`) to the server named in `.vix/fhir.json`, with no auth, a bearer token, or a SMART-on-FHIR backend-services client-credentials token, all taken from `FHIR_*` environment variables rather than the file. Responses open as pretty-printed JSON; an `OperationOutcome` is shown as readable issue lines first. **Tools → FHIR Bundle** browses a Bundle one row per entry (Enter opens the resource, `n` follows the `next` link). New crate `vix-fhir`; `vix_editor::Editor::new_tab_with_content_as`. Nothing is logged or written to disk.
- **REST Client** (T680): a `.http` buffer can hold many requests separated by `###`, and **Send HTTP Request** sends the one at the cursor. Adds `@name = value` file variables, `{{$guid}}`/`{{$timestamp}}`/`{{$datetime}}`/`{{$randomInt}}`/`{{$processEnv}}`/`{{$dotenv}}`, named-response chaining (`{{login.response.body.$.token}}`), `?`/`&` query continuation, `< file` bodies (confined to the file's folder), Basic-auth shorthand, and **Tools → Copy HTTP Request as curl**. `vix_http_client` gains `rest` and `send_response`/`Response`.
- **REST Client environments** (T680): `.vix/http-env.json` (a `$shared` section plus named environments; **Tools → HTTP Environment…** picks the active one, remembered per workspace). Variables resolve environment, then the file's `@name`, then `$shared`; put secrets in with `{{$processEnv NAME}}` and keep the file out of git. Also `{{$localDatetime}}`, `{{$aadToken}}` (from the Azure CLI, never cached or logged) and XML chaining with `{{name.response.body.//xpath}}`. New dependency `roxmltree`.
- **Advisory coverage CI job (T607)**: GitHub CI runs `cargo llvm-cov --workspace --cobertura` and uploads `cobertura.xml`, which the coverage gutter can load (see `docs/coverage`).
- **Legacy text encodings** (T661): Vix now opens UTF-16, UTF-8 with a BOM, windows-125x, ISO-8859-2/15, KOI8-R, GBK/gb18030, Big5, Shift_JIS, EUC-JP and EUC-KR files as editable text, shows the encoding in the status bar, and saves each file back in the encoding and BOM it was read in. A guessed encoding is only used when it round-trips the file byte for byte; otherwise the file still opens read-only, as before. **File → Reopen with Encoding…** and **Save with Encoding…** override the guess or convert a file. A character the file's encoding can't hold fails the save with a message naming it, instead of writing a substitute. Replace across files keeps each file's encoding too. New crate `vix-encoding`.
- **Dependencies open read-only** (T662): files under `read_only_paths` (by default the Cargo registry, `~/.rustup`, `/nix/store`, Homebrew's Cellar, `node_modules` and `site-packages`) open locked with a 🔒, so Go to Definition can't lead to an accidental edit; **View → Editor → Read-Only** unlocks one. Files under `ephemeral_paths` (default `**/.git/**`, e.g. `COMMIT_EDITMSG`) are left out of the saved session.
- **HL7 v2 view and MLLP send** (T685): new `vix-hl7` crate and **Tools → HL7 View** / **HL7 Send…**. The view lists the buffer's HL7 v2 (pipe-and-hat) message as numbered segments and fields (`PID-5.1`) using the delimiters `MSH` declares, decodes escape sequences, filters as you type and jumps to the field. Send asks for an explicit `host:port`, sends over plaintext MLLP on a background thread with timeouts, and opens the acknowledgement in a read-only tab. The parser is lenient and never panics; nothing is logged or saved, and sending needs the `http` capability. See `docs/hl7/index.md`.
- **IM menu** (T752, T754, T755): code-aware chat between **Git** and **Org**. A dock panel (**IM → Chat Panel**) lists conversations, shows each message as one line (`time author: text`) and has an input line with slash commands (`/me`, `/join`, `/part`, `/msg`, `/nick`, `/topic`, `/status`, `/clear`; an unknown command is an error, never sent). A local **Notes** conversation works in every build with no network. **Connect…** joins IRC (IRCv3 over TLS) through `[[im.accounts]]` in `config.toml`, with the SASL password read only from `VIX_IM_PASSWORD_<NAME>`. Enter on a `path:line` reference opens it, only inside the workspace. **Share Selection** shows exactly what will be sent and to whom first; **Share Location** sends `path:line:col`. The status bar shows `IM n unread` and `@` for a mention; **Status ▸ Busy** and **Notifications ▸** (`im.notify`, default mentions) decide when a status-line note appears; IM never opens or focuses anything by itself. `history = "disk"` keeps JSONL per conversation under the platform data directory, pruned to `history_days`; **Clear History** deletes it after a confirm. Received text is sanitized (controls, escape sequences, bidi overrides). New `[im]` settings and a new `im` capability feature (in `net` and `full`). Line threads came with T753 (next entry). See `docs/im/index.md`.
- **Threads on lines** (T753): **IM → Comment on Line…** starts a thread on the cursor's line (or the selected lines), or replies to the one there; the line shows `◆` in the gutter (`◇` once resolved). **IM → Threads…** lists every thread in the workspace with the selected one's messages (Enter opens it, `r` resolves or reopens); **Next Thread**, **Previous Thread** and **Resolve or Reopen Thread** are new IM items with palette entries. A thread follows its text as you edit (exact text, then its surrounding lines, else "outdated") and its new line is stored when the file is saved. Threads live one JSON file each in `.vix/im/threads/`, so they can be shared through Git; nothing pops up when one arrives. They need no network and work in every build. The editor's gutter-sign column now picks one sign per line in a fixed order — debugger line, breakpoint, thread, diff/coverage bar — and soft wrap now shows breakpoints and the stopped line too (new `vix_editor_core::editor::CommentMark` and `Editor::set_comment_marks`).
- **OC menu** (T700-T708): manage containers, images, volumes, networks and Podman pods on Docker, Podman or nerdctl through the engine CLI. A panel lists each kind with per-row actions (start, stop, restart, pause, logs to the dock, shell, inspect JSON, run, tag, pull, push, remove, prune), plus Compose Up/Down/Logs and Build Image. Every removing, running or network command shows its exact command first; commands are argument lists, never a shell; `oc_mode = "read-only"` limits OC to viewing. New settings `oc_engine` and `oc_mode`, a new `oc` capability feature, and the new `vix-oci` and `vix-oci-panel` crates. Registry login, Dev Containers and an App-level fake-engine test are not done. See `docs/oc/index.md`.
- **Git graph** (T681): **Git → Log → Graph…** (`git.graph`) opens an interactive commit graph with branch lanes drawn from the parent links, branch and tag decorations, a branch/tag filter (`Tab`), search (just type), and per-commit actions: `Enter` opens the commit as a read-only `git show` tab, `Ctrl+O` checks it out, `Ctrl+B` creates a branch at it, `Ctrl+P` cherry-picks it (checkout and cherry-pick ask first; a failed pick is undone) and `Ctrl+Y` copies its hash. History loads 200 commits at a time. The lane algorithm is the new pure `vix-git-graph` crate, property-tested over random commit DAGs. See `docs/git-graph/index.md`.
- **Cowork: edit together in real time** (T690-T696, `spec/cowork`, opt-in `cowork` build feature): **Tools → Cowork** hosts a session (a single-use, 10-minute invite; the host approves each guest by name and admits it view-only unless it says otherwise), joins one, shares buffers one by one, and shows everyone's cursors and selections in their own contrast-checked color, with their names in the status bar. Edits from any side merge without conflicts (a Loro CRDT, chosen in a measured spike; decision record in `spec/cowork`). Only the host writes to disk: a guest's Save asks the host. Undo and Redo in a shared buffer undo only your own typing. **Follow…** pins your view to another participant until you press a key. **Share File Tree** lets guests browse the project (`.gitignore` honored) and open files themselves, never `.env` files, `.git/`, `.vix/`, keys or credentials, and never a path or symlink that leaves the project. Everything travels Noise-encrypted and authenticated with no unencrypted mode and no server in between. New crates `vix-cowork` (the pure core: document, peers, permissions, paths, wire messages, presence, sessions) and `vix-cowork-net` (the encrypted transport). The wire format reserves room for session chat (T756). Not in the default or `full` build; build with `--features cowork`. Not yet: reconnecting after a dropped connection, content search across the shared tree. See `docs/cowork/index.md`.
- **Cowork: share your terminal, read-only by default** (T697, `spec/cowork`): **Tools → Cowork → Share Terminal** shows the host's integrated terminal to everyone in the session, after a confirmation that warns that everything it shows, including any password, token or key printed in it, will be visible. Guests open it with **Shared Terminal** (`Ctrl+]` hides it) and can only watch. **Allow Terminal Input** (confirmed again) lets guests with the `terminal` level type in it; each new share starts read-only again. The shell never leaves the host: guests receive its rendered screen (then only what changed), carried as five new `Channel::Terminal` messages in the same encrypted Cowork connection. The confirmation dialog now wraps a long message instead of cutting it off, and a terminal opened before the first frame starts at 24 x 80. Not yet: more than one shared terminal, scrollback, or input for one guest only.
- **Cowork session chat, roster and session notes** (T756, T759; `spec/cowork`, `spec/instant-message`; `cowork` build): every Cowork session now has a chat with nothing to set up. A **Session** conversation appears in the IM panel when a session starts and is dropped when it ends (never written to disk history, never opened on its own: a new line raises the unread count). Lines travel inside the session's encrypted connection as a new `Channel::Chat` (`Chat`, `ChatMuted`, tags 48–49; 50–63 stay reserved and are skipped by older and newer peers alike), carry text, `/me` actions, shared locations and snippets, and are signed by the host with the sender's verified identity (`ana #2`). While the session conversation is selected the panel lists every participant and the shared file their cursor is in; `/follow N` follows one. **Tools → Cowork → Session Notes** opens one Markdown buffer shared by the session through the same CRDT sync as a shared file (never saved to disk). The host can **Mute in Chat…** or **Remove Guest…** by number. Library: `vix_cowork::{ChatLine, ChatKind, Channel::Chat, GuestEvent::{Chat, Muted, PeerJoined, PeerLeft}, Handled::chat, session::check_chat, SharedPath::session_notes}`, `HostSession::{chat, set_muted, is_muted, kick}`, `GuestSession::{chat, is_muted}`, `wire::{MAX_CHAT_BYTES, MAX_NAME_BYTES}`, `vix_im::Command::Follow`, `PromptKind::{CoworkMute, CoworkRemove}`; `HostSession::new` now holds the empty notes document and `shared()` leaves it out. Not yet: private messages between two participants, chat history beyond the session, anchored threads over Cowork.
- **Project and per-language settings** (T627): a workspace's `.vix/settings.toml` is merged over your `config.toml` (tables key by key), and a `[languages.<id>]` table in either file sets `tab_width`, `indent_style`, `soft_wrap`, `format_on_save`, `trim_trailing_whitespace` and other per-buffer settings for one language. Later layers win: built-in, user, project, language. The project file applies only once the workspace is trusted, at the same prompt as `.vix/scripts/` (which now also asks for a settings file, in every build), and is never read for a remote workspace. Unknown keys are reported; in-app changes are saved to `config.toml` without copying the project's values into it; saving `.vix/settings.toml` applies it live. `vix-settings` gains `Settings::languages`, `Settings::for_language`, `merge_layer`, `unmerge`, `unknown_keys`, `language_key_problems` and `project_settings_path`; `ScriptTrustPrompt` is `#[non_exhaustive]` with a new `settings` field.
- **Live settings reload** (T626): saving `config.toml` (opened with **Vix → Settings…**) applies it at once, with no restart: the theme, keymap, language and time zone switch and the menus are rebuilt. A file that doesn't parse keeps the current settings and reports the error instead of falling back to defaults. **Vix → Reload Settings** (`vix.reload_settings`) re-reads the file on demand.
- **Copy over SSH and tmux with OSC 52** (T625): a new `clipboard_provider` setting — `"auto"` (default), `"system"` or `"osc52"`. With `auto`, copying over SSH (`SSH_TTY`/`SSH_CONNECTION` set), or when the system clipboard fails, writes the terminal's OSC 52 escape so the clipboard of the machine you are sitting at gets the text; under tmux it is wrapped in DCS passthrough (tmux needs `allow-passthrough on`). Paste under OSC 52 reads Vix's own last copy. `vix-clipboard` gains `Provider`, `Environment`, `select_backend`, `encode_osc52` and `configure`.
- **Completion that keeps up with typing** (T612): the LSP completion popup now narrows as you type (fuzzy-matched on each item's `filterText`, ordered by `sortText`) instead of closing on the next key, and Backspace widens it again; a server's incomplete list is re-requested as you type. Accepting an item replaces the server's `textEdit` range and applies its `additionalTextEdits`, so auto-import works, as one undo step; an item's commit characters accept it. Completion now opens on its own after you type a word character or one of the server's trigger characters (like `.`), after a 100 ms pause; turn that off with the new `lsp_auto_complete = false` setting to keep `Ctrl+Space` only. See `crates/vix-lsp/spec/index.md` ` Completion.
- **Snippet completions** (T613): Vix now tells language servers it accepts snippets, so accepting a completion like a function call inserts its parameters as fields — the first is selected, Tab moves to the next and then to the end, Esc stops. The import and range handling from T612 still apply. Snippet files and the Snippets picker gain nested placeholders (`${1:outer ${2:inner}}`) and choices (`${1|one,two|}`).
- **Inline diagnostics** (T614): a language server's diagnostic now shows as dimmed, severity-colored text at the end of its line, truncated at the window edge. The new `inline_diagnostics` setting picks the lines: `"cursor-line"` (default), `"all"` or `"off"`. When the cursor reaches a line with a diagnostic, the status bar shows it (`Error: …`), and **Go → Next/Previous Issue** always shows the message it lands on. For library users, `vix_editor_core::virtual_text` adds end-of-line virtual text that several producers can share.
- **Translations in Rhai plugins** (T735; [`docs/scripting`](docs/scripting/index.md#translating-a-plugin)): a plugin can ship `locales/<code>.toml` string tables, and its scripts read them with the new `tr(key)` / `tr(key, #{ name: value })` functions (`%{name}` placeholders) and `locale()`, so a plugin's command labels and messages appear in the user's language. Lookup follows Vix's own chain: the current locale, then without its region, then English, then the key itself. Changing the language reloads scripts. The `locales/` folder is data only (a `.rhai` file there never runs), it is covered by the plugin's trust digest, and a broken file is reported and skipped. No new capability: `tr` reads only the plugin's own strings. New `vix_script::Catalog`, `Runtime::set_locale`/`locale`/`load_with_catalog`, `DiscoveredScript::locales_dir` and `plugins::LOCALES_DIR`.
- **Rhai plugin installer** (T637): `vix --plugin install <git-url>[@rev]`, `list`, `update [name]` and `remove <name>` install git repositories of `.rhai` scripts into `<config dir>/scripts/<name>/`, pinned by commit in `<config dir>/plugins.lock`. A new plugin is disabled until you enable it in **Vix → Plugins…**; an update that changes its code, or a local edit, disables it again; removing or disabling forgets the trust; and a plugin with a symlink pointing outside its directory is refused. Plugin scripts run in the same sandbox as any other script.
- **Review a branch or commit range** (T665, partly): **Git → Review Range…** (`git.review`) opens `a..b`, a commit or a stash as one read-only multi-file diff, with Next/Previous Review Hunk. **Comment on Review Line…** saves a line comment in `.vix/review/<range>.json`, and **Export Review Comments** writes Markdown to paste into a pull request or an agent prompt. New `vix-review` crate and `vix_git::review_diff`. Stage/discard from the review buffer is not done yet.
- **Choose what the change gutter compares against** (T664): the new `git_gutter_base` setting (`head`, `index`, `disk` or `branch:<name>`) and **Git → Change Gutter Base…** choose the base. `index` stops marking staged hunks (T657), `disk` marks exactly the unsaved edits, and a branch marks the whole difference from it. New public `vix_git::GutterBase` and `vix_git::rev_blob`.
- **Filler rows in side-by-side Compare Files** (T671): the shorter side of each change now gets blank hatched rows, so both panes stay row-aligned below a change. Fillers are not text: the cursor skips them, a click on one lands on the next real line, and scrolling counts them. `vix_editor_core::Editor` gains `set_filler_rows`, `clear_filler_rows`, `filler_rows`, `filler_before` and `display_row`; `vix_diff_view::compare::fillers` computes them. They are drawn in unwrapped views only.
- **Windows on ARM release** (T658): `vix` now ships an `aarch64-pc-windows-msvc` `.zip` and `.msi`, built natively on GitHub's Windows ARM runner. The desktop GUIs stay x86_64-only on Windows.
- **Shebang language detection** (T658): a file with no extension, like `deploy` starting `#!/usr/bin/env bash`, now gets its syntax highlighting and comment prefix from the `#!` line (shell, Python, JavaScript, TypeScript).
- **View → Fold / Unfold** (T658): `editor.fold` folds the innermost range around the cursor, and `editor.unfold` opens it, without toggling (also in the command palette). Repeat Fold to fold outward a level at a time.
- **Open and discard changes from the Git panel** (T657): in **Git → Changes…**, `Enter` opens the selected file's diff against HEAD and `d` discards its unstaged changes after a confirm (staged changes stay; untracked files are refused, never deleted). New **Git → Diff with HEAD** / **Diff with Staged** actions (`git.diff_head`, `git.diff_index`) diff the active file, unsaved edits included.
- **Phosphor White Monochrome** theme: warm P4 white (`[230, 230, 215]`) on black, all one color like the other single-color themes.
- **Editable side-by-side Compare Files** (T660): **Tools → Compare → Compare With File…** and `vix --diff OLD NEW` (so also `git difftool`) now open both files as real, editable tabs side by side. The panes scroll together, the gutter marks each side's changes, **Next/Previous Difference** step through them, and **Copy Change to Left/Right** copy the change at the cursor across as one undo step (like vimdiff `do`/`dp`). Saving a side saves that file. **Show as Unified Diff** keeps the read-only unified view, which an untitled buffer still gets. The shorter side of a change gets filler rows (T671). See `docs/diff-view/index.md`.
- **Pipe the selection through a shell command** (T659): **Edit → Lines → Pipe Through Command…** replaces the selection (or the whole buffer) with a command's output, as one undo step, and **Insert Command Output…** inserts the output at the cursor. Both are in the command palette, and the Emacs keymap binds `M-|`. A command that fails or runs past 10 seconds leaves the buffer unchanged and shows its stderr in the bottom dock. Builds without the `tasks` feature leave both out. See `crates/vix-editor/spec/pipe-selection/index.md`.
- **Linux packages** (T668): every release now carries native `.deb`, `.rpm` and Arch `.pkg.tar.zst` packages of `vix-tui` and the four released desktop GUIs, for x86_64 and aarch64. Install with `sudo apt install ./vix-tui_*_amd64.deb`, `sudo dnf install ./vix-tui-*.x86_64.rpm` or `sudo pacman -U ./vix-tui-*.pkg.tar.zst`. They need glibc 2.35+ (Ubuntu 22.04+, Debian 12+, Fedora 36+). Each package is install-tested on Debian, Ubuntu, Fedora and Arch before upload. See `spec/linux-packages/index.md`. (Landed on 1.8.0's release day: the 1.8.0 GitHub Release's assets already include these packages.)
- **File → Save All** (T654): saves every modified file tab (also in the command palette), reports how many were saved, and stops at the first failure. The `save_all` action used to save only the active tab.
- **Website social cards and theme gallery** (T740, T741): every page of the website now carries Open Graph and Twitter card tags (title, description, URL and image) with a new 1200×630 PNG social card built around a real screenshot of Vix, and the features page has a theme gallery: one real screenshot per bundled theme (all 21) in a carousel with previous/next buttons and a button per theme. The screenshots (`docs/demos/themes/*.png`) and the card (`docs/demos/social-card.png`) come from the new `scripts/render-theme-gallery.py`, which runs the real `vix` release binary in a pseudo-terminal on a copy of the demo workspace, feeds its output to a terminal emulator (pyte) and paints the emulated screen to PNG; it needs no headless browser.
- **`vix-lsp`: `Lsp::take_edit_replies()`** (T652) returns formatting and linked-editing replies as `EditReply`, tied to the document they were requested for and version-checked; `LspEvent::Edits` and `LspEvent::LinkedRanges` are no longer emitted. `vix-editor` gains `Editor::reload_clean_from_disk_checked`, which reports refused files.

### Fixed

- **Large files: ~9× less memory and no idle CPU** (T749; [`docs/performance`](docs/performance/index.md#startup-and-memory-vs-other-editors-t744)): a 100 MB log now holds 126 MiB instead of 1.1 GiB (Vim 117 MiB, Neovim 130 MiB), and with no input Vix uses no CPU instead of ~7.5% of a core. Every frame used to copy the whole buffer to size the horizontal scrollbar; the longest line is now cached until the next edit and measured in place. Opening streams plain UTF-8 straight into the buffer instead of holding a second file-sized copy, and no longer copies the text for persistent undo (unless a saved history exists) or for test code lenses in files with no test syntax. Whole-buffer copies allocate once instead of growing by doubling.
- **No terminal queries at startup** (T749): the image-support probe (kitty graphics query, `ESC [ c`, `ESC [ 16t`, `ESC [ 5 n`) now runs the first time an image is opened, so a terminal that never answers it no longer delays the first screen by ~250 ms. Images given on the command line (`vix photo.png`) now open too; before, the probe ran after them and they were refused.
- **Reference VS Code keymaps** ([`keymaps/`](keymaps/index.md)): the three `keymaps/visual-studio-code-for-{linux,macos,windows}/keybindings.json` files were saved GitHub HTML pages, not keybindings. They now hold VS Code 1.144.0's real default keybindings, downloaded from the raw files of `codebling/vs-code-default-keybindings`, with the source, commit and date recorded in `keymaps/index.md`. These files are reference material only (Vix's VS Code keymap is the hand-written table in `vix-keybindings`), so the editor's behavior is unchanged. A new test, `tui/tests/keymaps_reference.rs`, parses every `keymaps/**/*.json` as JSONC and fails if one is not a keybindings array.
- **Go → Next/Previous Issue lands on the diagnostic** (T614): it used to put the cursor one line above it, so Next Issue could get stuck.
- **Blame with unsaved edits** (T657): Blame Line and inline blame now blame the buffer as shown (`git blame --contents -`), so after inserting or deleting lines they no longer report another line's commit.
- **The single-color themes are all one color**: they no longer highlight code in another theme's blue, orange and green, draw a blue cursor, or show gutter marks, spell-check underlines, diagnostics or the terminal pane in other colors. Each now draws the whole screen in its own color on black, with a reverse-video cursor. See "Single-color themes" in `crates/vix-theme/spec/index.md`.
- **Keybinding reference tables** (T659): a key containing `|` (the Emacs Org `C-c |` binding) no longer breaks its row in `docs/reference/keybindings-emacs.md`.
- **Git from a repository subdirectory** (T650): when Vix is started in a subdirectory of a repository, the diff gutter, hunk list, Stage/Unstage Hunk, the Git panel's Stage Selected, file history and Open File at Revision now use the right file. They could read a same-named file at the repository root, and Stage Hunk could overwrite that file's index entry. JJ actions are offered from a subdirectory of a jj repository too.
- **Git paths are literal** (T651): staging a path such as `app/[id]/page.tsx` no longer also stages `app/i/page.tsx`.
- **LSP formatting edits go to the right file** (T652): formatting and format-on-save edits apply to the file they were requested for, not whichever tab is active when the server replies. Edits computed against text that has since changed are dropped with a status message instead of corrupting the file. Linked-editing ranges get the same check.
- **Editable search results and Replace in Files** (T653): a line that changed after the search is skipped and reported instead of being overwritten. Writes keep CRLF line endings, the final-newline state, indentation and text past the 120-character preview, go through the atomic writer, refuse files open in read-only tabs, and change a file open with unsaved edits in its buffer only, instead of silently saving those edits.
- **Save As asks before overwriting** (T654) an existing file, and refuses a target that is a dangling symlink.
- **Reloading after a branch switch or external change** (T656) applies the same guards as opening a file: a path replaced by a FIFO or device, a file past the size limit, or a binary file is not read; the buffer keeps its text and a warning says why. Non-UTF-8 files reload read-only.
- **The `vix-db` tests no longer touch the OS keyring** (T639). The keyring is now opt-in (`vix_db::secret::use_system_keyring`), which `vix` and the desktop GUIs turn on at startup, so a slow macOS Keychain lookup can't time out a test, and a test can't read a real saved password.

### Security

- **A session save no longer forgets the script-trust answer** (found in T714): saving a workspace's session on exit replaced its whole entry, resetting `scripts_trusted` (T132) to "not asked". `Session::set_workspace` now carries both trust decisions forward.
- **The workspace script-trust prompt needs an explicit `y`** (T655): it no longer accepts Enter, and ignores keys pressed within 250 ms of opening, so an Enter typed ahead of the startup or reload prompt can't approve a cloned repository's `.vix/scripts`.
- **Dependabot alerts cleared.** The website moves from a SvelteKit 3 prerelease to stable 3.1.0 (and adapter-static 4.0.0), fixing two SvelteKit advisories (enhanced-form open redirect; cache-control XSS in prerendered pages). `vix-egui` and `vix-iced` turn off muda's default `gtk3` feature: muda is macOS-only here, but the feature still put GTK 3 and the unsound glib 0.18 (GHSA-wrw7-89jp-8q8g) into `gui/Cargo.lock`.

### Changed

- **Slimmer hosted CI (T762).** A push or pull request now runs one Linux job (fmt, clippy, build, test, rustdoc, generated references) plus the docs checks, and a docs-only change skips the Rust job. The macOS/Windows test matrix, feature combinations, semver, offline tests, coverage, MSRV, binary size and the GUI matrix moved to a weekly schedule, version tags and `workflow_dispatch` (mutants and the chaos monkey already ran there); nothing was removed. Newer pushes cancel superseded runs. Codeberg's docs checks moved to a new `.forgejo/workflows/docs.yml`; `.gitlab-ci.yml` gained a note that its pipeline is paused by CI-minute quota. Spec: [`spec/ci`](spec/ci/index.md).
- **ACP `initialize` advertises the terminal capability (T635).** The client now sends `clientCapabilities.terminal = true`; every command an agent asks to run still needs the user's yes.
- **Code annotations, group 4.** Module docs, private-item rustdoc, WHY comments and runnable examples for 25 crates (calendar, choice-list, civil-date, contact-panel, the two convert tools, cowork, doctor, editorconfig, file-browser-panel, fileops, format-tool, commit graph, html-character-picker, markdown-preview, nerd-font-picker, palette, review, script, tasks, text-information-panel, theme-model, time-zone-model, uuid-tool, workspace-dashboard-panel). Documentation only; no behavior change. `vix-theme-model::to_json` no longer claims a `# Panics` section (it returns an empty string on the impossible failure).
- **Rustdoc and comment pass over the App shell's drawing and entry points.** `tui/src/ui.rs` and `ui/`, the binary and its CLI modules, and the desktop front ends under `gui/` gain rustdoc on previously undocumented items and a few why-comments; a stale comment on the SQL editor's renderer was corrected. Documentation only, no behavior change.
- **Dependency refresh.** Both lockfiles (`Cargo.lock`, `gui/Cargo.lock`) updated to the latest releases compatible with Rust 1.97 (`crc32fast`, `encoding_rs`, `log`, `pulldown-cmark`, `sysinfo`, `unicode-properties`, plus `unicode-script` in the GUI workspace), and `vix-egui` moves to `fontique` 0.12. `evalexpr` (AGPL from 12.0), `vt100` 0.18 and `keyring` 4 (both need call-site migrations) stay where they are.
- **One overlay table orders drawing and keys** (T611, step 1; [`spec/overlay-priority`](spec/overlay-priority/index.md)): every modal layer has one row in `OVERLAYS` (`tui/src/app/overlays.rs`); the frame draws the open rows in table order and a key goes to them in reverse, so the layer drawn on top always takes the key. Where the old key chain disagreed with what was drawn (only with two layers open, for example the calendar or clock under a panel, or a confirmation over the workspace search), the key now follows the picture.
- **The list choosers are one `Chooser` enum** (T611, step 2, first slice; [`spec/overlay-priority`](spec/overlay-priority/index.md)): fifteen `App::*_chooser` `Option` fields (branch, stash, worktree, task, script, plugin, location, capture, refile, recent, encoding, macro, clipboard, workspace, HTTP environment) became one `App::chooser: Option<Chooser>`, so two of them can no longer be open at once; opening one replaces the other. Drawing, keys and mouse behave as before.
- **The info panels are one `InfoPanel` enum** (T611, step 2, second slice; [`spec/overlay-priority`](spec/overlay-priority/index.md)): seven `App::*` `Option` fields (system info, LSP status, file info, text info, media type, Nerd Font palette, ASCII table) became one `App::info: Option<InfoPanel>`, so two of them can no longer be open at once; opening one replaces the other. Drawing, keys and mouse behave as before.
- **The edit surfaces are one `EditSurface` enum** (T611, step 2, last slice). The table, outline, JSON/YAML, byte and SQL editors and the Org Column View are now one `App::edit: Option<EditSurface>`, so two of them can no longer be open together; opening one replaces another. Each keeps its row in the overlay table, so drawing and key routing are unchanged. Spec: [`spec/overlay-priority`](spec/overlay-priority/index.md). Internal API only; the `App` fields `edit_table`, `edit_outline`, `edit_value`, `edit_bytes`, `edit_sql` and `column_view` are replaced by `App::edit`.
- **Open Remote, the remote status and a connection-lost state** (T713; [`docs/remote-editing`](docs/remote-editing/index.md)): **File → Open Remote…** lists recent remote names and takes a new `ssh://…` or `/ssh:…` one, then connects on a background thread (the status bar shows *connecting*) and makes the folder the workspace. It connects with `ssh`'s `BatchMode`, so it never prompts under the UI: a new host key or a locked key fails with a message saying to run `ssh host` once (or `ssh-add`), or to start Vix with `vix ssh://…`, which connects before the UI and can prompt. The status bar shows the remote host. When an operation reports the connection gone, a persistent *connection lost* segment and a warning appear, buffers are kept, saves (and the once-a-second change poll) stop instead of failing one by one, and **File → Reconnect Remote** brings it back. In a remote workspace every save checks the file is still the version the buffer last read or wrote (length and modification time, captured on open, reload and save) and otherwise asks: overwrite, compare (a diff of the file on disk against the buffer), or cancel. Local files keep today's behavior (no check). Library: `App::{adopt_remote, open_remote, poll_remote, remote_host, remote_connection_lost, remote_busy, remote_untrusted, with_ssh_options}`, `vix_editor::editor::{DiskStamp, Flags::CHECK_CONFLICTS}`, `Tab::disk_stamp`, `Editor::save_active_overwriting`, `PromptKind::OpenRemote`, `ConfirmKind::{SaveConflict, TrustRemote}`, `vix_session::{Session::recent_remotes, push_recent_remote, set_remote_trusted, WorkspaceSession::remote_trusted}`; `vix::remote::connect_cli` returns the `SshTarget`.
- **Remote workspace trust** (T714): a remote workspace is untrusted until you say otherwise. Vix asks once per host and path (`y` trusts, `n` keeps restricted mode; keys typed ahead of the prompt are ignored) and remembers the answer in the local session file; **File → Trust Remote Workspace…** asks again. Until trusted, its tasks, project commands, run configurations, test lenses, the debugger, language servers, project scripts and a project-local Prettier don't run, and the status bar says *restricted*. Host keys are `ssh`'s business: Vix never passes `StrictHostKeyChecking` or a password, and a test checks that no secret from the settings reaches `ssh`'s argv.
- **Remote editing over SSH, experimental** (T712; [`docs/remote-editing`](docs/remote-editing/index.md), [`crates/vix-authority/spec/ssh`](crates/vix-authority/spec/ssh/index.md)): `vix ssh://[user@]host[:port]/path` (or TRAMP's `/ssh:host:/path`) works on a folder on another machine with nothing installed there. Vix connects once before the editor starts, so `ssh` can prompt as usual, then shares that connection (`ControlMaster`, with sockets in a private 0700 directory) for every file operation and process; your `ssh_config` applies. Remotely it needs only POSIX `sh` and coreutils (GNU, BusyBox, BSD or macOS `stat`), under any login shell, `fish` and `csh` included. Saves are atomic (temp file and `mv` in the same directory, mode kept, written through links). No dialog, status indicator or connection-lost state yet (T713). Library: `vix_authority::ssh::{SshAuthority, SshOptions, SshTarget, TargetError, quote}` (`ssh` feature for the authority), `Authority::write_atomic_if_unchanged` with `WriteConflict` and `same_version` (an mtime+size check before overwriting; in the conformance suite), and `vix_fileops::{decode_text, encode_like}`.
- **A real-`sshd` test for remote editing** (T719): `scripts/test-ssh-local` starts a throwaway, non-root `sshd` on `127.0.0.1` with generated keys and its own client configuration (host-key checking on, `~/.ssh` untouched) and runs the SSH authority's conformance suite over it; the new GitHub-only `.github/workflows/ssh.yml` runs it when `crates/vix-authority` changes or on demand. See "Testing against a real host" in [`docs/remote-editing`](docs/remote-editing/index.md).
- **Remote search and git** (T715; [`docs/remote-editing`](docs/remote-editing/index.md)): over SSH, Find in Workspace, Search in Workspace (to dock), the TODO finder and Todo Tree, and go-to-definition without a language server run one `rg --json` on the remote machine (or `grep -rnF` for a plain-text query when `rg` isn't there) through the authority, instead of reading every file one round trip at a time. Each reported line is re-checked with Vix's own regex and only indexed files count, so the results, order and counts match a local search; unsaved buffers are still searched as edited. A regular expression without `rg` falls back to reading each file. `vix-git` now finds the repository top level with `--show-cdup` (joined to the workspace path) instead of git's absolute `--show-toplevel`, so it stays a path of the machine the workspace is on, and the SSH authority changes directory with `cd -P`, as a local `chdir` does. Library: `Authority::is_local` (`true` only for `LocalAuthority`), `vix_workspace_search::tool::{ToolQuery, Tool, ToolLine, parse_rg_json, parse_grep}`.
- **Remote language servers, debugger, tasks and terminal** (T716; [`docs/remote-editing`](docs/remote-editing/index.md)): in an SSH workspace, once trusted, language servers and debug adapters run on the remote machine over the `ssh` channel with the remote paths as their `file://` URIs, root and workspace folders, and every reply (definition, references, rename and other workspace edits, call hierarchy, diagnostics, code actions, debugger stops) opens or writes the remote file. Each server or adapter is looked up on the remote `PATH` first, so one that isn't installed there fails to start (and shows as failed in **LSP Status**) instead of crash-looping; it starts in the workspace folder; `initialize` sends `processId: null` (this machine's process id means nothing there); and diagnostics are no longer canonicalized through a round trip on every frame. **Tools → Terminal** opens `ssh -t` over the same shared connection into your remote login shell in the workspace folder (in the remote home folder while the workspace is untrusted); a local workspace's terminal is unchanged. Tasks, project commands, run configurations and **Run Command…** use the shell of the machine they run on, so a Windows client runs `sh` on its POSIX remote. Library: `Authority::shell_is_posix`, `Authority::terminal`, `vix_authority::can_run`, `Dap::set_workdir`; `vix_terminal::Terminal::open_command` takes any `OsStr` program and arguments.
- **Container workspaces and dev containers** (T718; [`docs/remote-editing`](docs/remote-editing/index.md#containers), [`crates/vix-authority/spec/container`](crates/vix-authority/spec/container/index.md)): open a folder inside a running Docker or Podman container, a Kubernetes pod's container or a WSL distribution the way you open one over SSH: `vix docker://web/srv`, `podman://user@ctr/path`, `k8s://namespace/pod/container/path`, `wsl://distro/path`, on the command line or in **File → Open Remote…**. Every file operation, search, git, task, language server and the terminal run inside through the engine's `exec`; saves are atomic and conflict-checked, a stopped container shows as a lost connection, the workspace is untrusted until trusted, and the remote agent (`remote_agent`) works inside too. Docker and Podman receive environment variables by name, never on the command line. **OC → Open Workspace in Container…** (`w` on a running container) and **OC → Reopen in Dev Container** (asks first, then runs `devcontainer up` with the `devcontainer` CLI and opens the container it reports, trusted). Kubernetes and WSL are so far tested against a stand-in only. Library: `SshAuthority` is now `ShellAuthority<SshTransport>` (same API), with `vix_authority::ssh::{ShellAuthority, Transport, SshTransport}`, `ssh::quote::sh_argv`, `vix_authority::container::{ContainerTarget, ExecKind, ContainerAuthority, ExecTransport, ExecOptions}`, `vix_authority::remote::{RemoteTarget, ConnectOptions, Connection}`, `TargetError::BadName`, `vix_oci::devcontainer`, `vix_oci_panel::Request::OpenWorkspace`; `App::adopt_remote` takes any `Into<RemoteTarget>`, new `App::{with_exec_options, with_devcontainer_cli}`, and `vix::remote::connect_cli` returns a `RemoteTarget`.
- **Remote agent** (T717; [`docs/remote-editing`](docs/remote-editing/index.md#the-remote-agent), [`crates/vix-authority/spec/agent`](crates/vix-authority/spec/agent/index.md)): `vix --remote-agent` serves a length-prefixed binary protocol on stdin/stdout (versioned handshake requiring the exact same Vix version, request ids, batches, file watches, a 64 MiB cap on every frame and hostile-input-safe decoding), answering file operations with the local authority on its machine and starting no process. Over SSH, Vix now uses a `vix` of the same version already on the remote machine (its `PATH`, or `~/.cache/vix/agent/<version>/vix`) for every file operation instead of one shell command each, and falls back to the shell commands for anything it can't do. The new `remote_agent` setting: `"installed"` (default; never writes to the remote machine), `"upload"` (also copies this `vix` there when the remote OS and architecture match; the copy's SHA-256 is checked on the remote side before it is made executable, and it is run once to confirm its version, or nothing is installed) or `"off"`. The once-a-second check for files changed on disk is now one round trip for all open files, with or without the agent. Library: `vix_authority::agent::{wire, serve, serve_stdio, AgentAuthority, Watch, VERSION}`, `Authority::metadata_batch`, `vix_authority::ssh::{AgentMode, AgentStatus, same_platform}`, `SshOptions::{agent, agent_binary, with_agent, with_agent_binary}`, `SshAuthority::{start_agent, agent_status, agent_running, upload_agent, watch, options}`; `vix::remote::connect_cli` takes the `remote_agent` setting and also returns a note for the Messages drawer.
- **Background commands' no-prompt environment travels with the command** (T712): `GIT_TERMINAL_PROMPT`, `GCM_INTERACTIVE` and `GIT_SSH_COMMAND` are now part of the process description, so a remote authority sets them on the remote side; the AI `cli` provider always runs on this machine; `vix-git` resolves `git` on the remote `PATH` under a remote authority.
- **IM code references and review threads use the workspace authority** (T710 follow-up): opening a message's code reference and the anchored threads in `.vix/im/threads/` read and write through the authority, so they follow a remote workspace. Thread files are now written atomically.
- **Workspace file access and process spawning go through one authority** (T710, T711; [`crates/vix-authority`](crates/vix-authority/spec/index.md)), the groundwork for remote editing. New crate `vix-authority`: the `Authority` trait, `LocalAuthority` (installed by default, doing exactly what Vix did before), a temp-dir-backed `FakeAuthority` and a shared `conformance` suite. Opening, saving, the explorer, File → Open, the file finder, tasks, Org and Org-roam, workspace files, `.http` environment and body files, and every git, jj, shell, language-server, debug-adapter and Prettier process now use it; configuration, themes, session, undo history, IM, credentials and temp files deliberately stay on the local machine (the spec lists each one and why). No behavior change.
- **Single-color themes renamed**: `Phosphor Green` → `Phosphor Green Monochrome`, `Phosphor Amber` → `Phosphor Amber Monochrome`, `Safelight Red` → `Safelight Red Monochrome`. A saved setting that names an old theme still finds it.
- **Docs are spell-checked** in `scripts/check-docs` (CSpell; required in GitHub and Codeberg CI), and the existing spelling findings are fixed.
- **README and website rewritten for new visitors**, and the website now uses the current Lily design system (PickerBar 0.5 with docs search, theme, language, text size and share pickers; 57 themes from `@lilydesignsystem/themes`).
- **Dependencies updated (2026-10-30).** The MSRV moves to **Rust 1.97** (stable is 1.99; `rust-version`, the GitHub `msrv` job, GitLab's `rust:1.97` image and the Codeberg toolchain move together). Manifest bumps: `getrandom` 0.2 → 0.4 (`getrandom::fill`), `sysinfo` 0.39 → 0.40 (System Information now leaves out facts the platform can't report instead of failing), `etcetera` 0.10 → 0.11, and the compatible `arboard` 3.7, `rhai` 1.27, `rust-embed` 8.13, `tokio` 1.54.1, `tree-sitter-md` 0.5.4; `cargo update` refreshes the root, `gui/` and `fuzz/` lockfiles (among them `ureq` 3.5, `uuid` 1.29, `icu_*` 2.4, `pest` 2.9.5, `cc` 1.10, `wasm-bindgen` 0.2.130). Not taken: `keyring` 4 (a rewrite around separate credential-store crates), `vt100` 0.18 (`NonZeroU16` sizes and `String` screen dumps through the Cowork terminal mirror), `fontique` 0.12 (egui, parley and Slint are all on 0.11) and `evalexpr` 12+ (AGPL). Dependabot no longer ignores `getrandom` or `ureq`. GitHub Actions: `actions/checkout` v7 (not in `release.yml`: dist generates that file, and it rejects a hand-edited copy), `actions/upload-artifact` v7, Docker's setup, login and build-and-push actions (v4, v4, v7); dist 0.33.1. Website: Svelte 5.57.3, Vite 8.3.5, svelte-check 4.7.7, `@sveltejs/vite-plugin-svelte` 7.3.1, `@lilydesignsystem/svelte-picker-bar` 0.5.1, pnpm 11.28.9, and its deploy workflow's Pages/pnpm/Node actions; TypeScript stays on 6 (SvelteKit 3.1's tsconfig check rejects 7).
- Documentation only: module docs, private-item docs, why-comments and runnable examples for 23 crates (acp, ai-panel, ascii-character-picker, base-tool, checksum-tool, convert-from-json-into-csv-tool, dap, edit-sql, hex-rgb, http-client, left-dock, list-state, macros, oci-panel, org-table, qr-tool, system-information-panel, theme, theme-editor-panel, undo-store, unit-converter-tool, url-tool, workspace-search); no behavior change.
- **Code documentation pass (group 5).** Added rustdoc and explanatory comments to the private items, fields and trait impls of `vix-lsp`, `vix-lsp-core`, `vix-im-irc`, `vix-hl7`, `vix-jupyter`, `vix-jupyter-core`, `vix-i18n`, `vix-jwt-tool`, `vix-session`, `vix-textops`, `vix-edit-outline`, `vix-edit-table`, `vix-clock-panel` and `vix-convert-tabular`, and fixed one broken intra-doc link. Documentation only; no behavior change.
- **`vix-db` documentation pass.** Module docs, rustdoc (with runnable examples for the pure functions) and inline comments across `crates/vix-db/src`; documentation only, no behavior change.
- **Code documentation for the App shell.** Rustdoc and inline comments were added across
  `tui/src/app.rs` and `tui/src/app/` (chooser, panel and Cowork handlers, search and
  query-replace, explorer and mouse routing). Documentation only; no behavior change.
- **Code documentation pass (group 0).** Module, item and inline documentation (plus runnable examples) for `vix-editor-core`, `vix-im`, `vix-mcp-server`, `vix-oci`, `vix-project-env`, `vix-roam`, `vix-encoding`, `vix-input` and 14 smaller crates; no behavior change. Fixed several stale docs (for example `vix_roam::slugify`, `vix-column-view`'s `Outcome::Close`).
- **Code documentation pass, group 2.** Module docs, rustdoc, example tests and why-comments across `vix-authority`, `vix-git`, `vix-keybindings`, `vix-large-file`, `vix-modal`, `vix-cowork-net`, `vix-diff-view`, `vix-edit-value`, `vix-structural-replace` and 15 small tool/panel crates. Comments only; no change in what the code does. Fixed two stale docs (`vix_authority::install`, `vix_diff_view::build`).
- **Code annotations, batch 3 (docs only).** Module, item and inline documentation across 25 crates (`vix-menu`, `vix-editor`, `vix-settings`, `vix-org`, `vix-terminal`, `vix-fhir`, and others); no behavior change.

## [1.8.0] - 2026-10-25

### Added

- **Desktop GUIs, experimental** (T641, T642, T646): `gui/` builds two front ends that run the whole of Vix — every panel, overlay and dock — in a native window on macOS, Windows and Linux, so the toolkits can be compared: `vix-gpui` (GPUI Kit) and `vix-egui` (egui/eframe, with IME input), each a complete implementation with no common GUI library. Both have a native menu bar (egui: macOS) with a system open-file dialog, and closing the window runs Vix's own quit flow. Run with `cargo run --manifest-path gui/Cargo.toml --release -p vix-gpui` or `-p vix-egui`. See `gui/spec/index.md`.
- **More desktop GUIs** (T647): `vix-iced` (iced), `vix-gtk4` (GTK 4: Pango text, a native GIO menu bar and file chooser on every platform) and `vix-slint` (Slint, used under the GPLv3, so `vix-slint` is GPL-3.0-only), each a complete, self-contained front end like the first two. Run with `cargo run --manifest-path gui/Cargo.toml --release -p vix-iced` (or `vix-gtk4`, `vix-slint`); see `gui/spec/index.md` for how they compare.
- **Desktop GUI distributions** (T645, T647): releases now ship `vix-gpui`, `vix-egui`, `vix-iced` and `vix-slint` alongside the terminal app — `brew install vixide/tap/vix-gpui` (or `vix-egui`, `vix-iced`, `vix-slint`), shell and PowerShell installers, archives for macOS and Linux (x86_64 and aarch64), and a Windows `.zip` and `.msi`.

### Changed

- **Binary licenses follow each framework and its dependencies** (T648): Vix's source stays under all five licenses, but each distributed binary now declares and ships (`LICENSE` in its package) only those its linked code allows. `vix`, `vix-gpui`, `vix-egui`, `vix-iced` and `vix-gtk4` are `Apache-2.0 OR BSD-3-Clause OR MIT OR GPL-3.0-only`: GPUI is Apache-2.0 only, and every binary links Apache-2.0-only crates, which the FSF holds incompatible with GPL-2.0-only. `vix-slint` is `GPL-3.0-only` (Slint). `scripts/check-binary-licenses` recomputes this on every CI run. The root `LICENSE` now points at the license texts' real directory, `docs/licenses/`.
- **The terminal UI is now the `vix-tui` package in `tui/`** (T643), a sibling of the desktop GUIs in `gui/`; the repository root is a virtual Cargo workspace. The command is still `vix` and the npm package is still `vix`; the Homebrew formula becomes `vix-tui` (`brew install vixide/tap/vix-tui`, T645), but the crate published to crates.io is now `vix-tui` (the `vix` crate stays at 1.7.1), and release archives and installer scripts are named `vix-tui-*` — the install one-liners become `…/latest/download/vix-tui-installer.sh` (and `.ps1`) from the next release on.
- **Backend-neutral input** (T640): key and mouse handling throughout Vix now uses the new `vix-input` crate's event types instead of crossterm's; only the terminal event loop converts crossterm events. No behavior change in the terminal.
- **No unchecked `unwrap`/`expect` in shipped code** (T603): draw functions now bail out with `let … else` instead of unwrapping an `Option` they just checked, and `clippy::unwrap_used`/`expect_used` are enforced workspace-wide (tests exempt via `clippy.toml`; the remaining provably-safe sites carry `#[expect(.., reason)]`).
- **One lint policy** (T599): `unsafe_code`, `missing_docs` and `clippy::pedantic` now live in `[workspace.lints]`, and every crate and target (tests, benches, examples, build scripts) inherits them; `allow` attributes now need a `reason`.
- **`Editor::set_clipboard` is deprecated** (T649) in `vix-editor-core`: use `Editor::copy_to_clipboard`, which cannot fail and returns nothing. `set_clipboard` keeps its 1.x signature and will be removed at 2.0.
- **Smaller crate**: the published `vix` package no longer includes the project website
  (`vixide.github.io/`), CI definitions or agent settings; none are read by the build or tests.

## [1.7.1] - 2026-10-21

### Changed

- **HTTP client library** (security): `ureq` 2 → 3 for the HTTP client and the AI providers.
  ureq 2 pinned `webpki-roots` 0.26, whose bundled roots trust the distrusted emSign
  intermediates (RUSTSEC-2026-0381); ureq 3 uses the fixed 1.x. Response header names
  in the HTTP client's output are now lower-case, and JSON bodies are sent compact.
- **TLS certificates**: `rustls-webpki` 0.103.16 and `webpki-roots` 1.0.10 (RUSTSEC-2026-0382/0381).
- **tree-sitter 0.27**: updated the syntax-highlighting query code for the `QueryMatch::captures()` accessor.

## [1.7.0] - 2026-10-20

### Added

- **Chaos monkey `--rtl 1`** (T564): runs the random-input driver in Arabic with
  bidi reordering and the mirrored layout forced on; the nightly chaos workflow
  runs it as a second pass.

- **Spawn-site guard** (security): `tui/tests/spawn_sites.rs` fails the build when a
  source file outside a documented allowlist can start a child process, so the
  minimal build's "starts no other program" property cannot regress unnoticed.

- **Right-to-left text order** (T564): after each frame is drawn, stretches of
  Arabic (and other RTL) text are reordered into visual order per UAX #9, with
  numbers and Latin runs kept left-to-right and borders and column gaps held in
  place. New `bidi` setting: `auto` (default; on for a right-to-left UI language),
  `on`, `off` (for terminals that reorder text themselves). New `mirror_layout`
  setting (same values) swaps the docks and the editor's scroll bar to the
  opposite sides, including dock-resize dragging, and mirrors the menu bar (first
  menu rightmost, dropdowns and submenus open leftwards, dock toggles at the left),
  and right-aligns the explorer, menu dropdown, messages and bottom-dock text (indentation
  grows from the right), swaps the status bar's halves, right-aligns the tab strip and the dialogs (the Find box and Calculator move their click
  rectangles with the drawing).

- **Large files ask, binary files open in the byte editor** (T571): a file over
  `large_file_mb` (default 50, `0` never asks) now asks "open it anyway?" instead of
  failing, up to a 1 GiB ceiling; a binary file asks to open in the byte editor, which
  saves the bytes straight back to the file (no lossy text round trip). The same FIFO,
  size and binary guard now covers Insert File, Revert, Compare with File, `--diff` and
  the TODO finder.
- **A terminal pinentry no longer corrupts the screen on commit** (T570): with
  `commit.gpgsign=true` and a curses/tty `pinentry-program`, Git → Commit and Amend show
  a translated hint instead of running a command that would draw over Vix.
- **A gutter-diff benchmark** (T574): `tui/benches/gutter_diff.rs` covers unchanged, lightly
  edited and heavily rewritten buffers up to 40,000 lines, plus the line cap.
- **Scroll bar markers** (T578): the editor's scroll bar track shows colored `┃`
  marks where git changes, diagnostics and search matches are (diagnostics win a
  shared row, then git changes, then search), with the `●` thumb drawn on top.
  Turn them off with `show_scrollbar_markers = false`.
- **A chaos monkey for the real `App`** (T575): `tui/examples/chaos_monkey.rs` feeds
  seeded random key, mouse, paste and resize streams into the app on a
  `TestBackend`, each iteration under a watchdog, and checks that the cursor and
  selections stay inside the text. A panic or hang prints the seed, the Vix frames
  and the last events, and `--seed N --iterations 1` replays it. It runs in a
  sandbox (empty `PATH`, throwaway `HOME`), nightly via
  `.github/workflows/chaos.yml`, with a tiny smoke in `scripts/check`.
- **`theme = "auto"` follows the terminal's light/dark background** (T579): at
  startup Vix asks the terminal for its background (OSC 11, 200 ms limit), then
  `COLORFGBG`, then assumes dark, and applies the new `theme_light` /
  `theme_dark` setting (defaults `light` / `dark`). Asked once per launch, and
  only when `theme` is `"auto"`.
- **The System/File/Text Information panels (Tools menu) are now
  localized** (self-audit, T563): all three panel crates called `t!()`
  zero times — every row label (`Operating System`, `Total RAM`,
  `Characters`, `Size`, `Last modified`, …) was a hardcoded English
  string regardless of the active locale. New `locales/info.yml`
  translates all 45 labels across all 15 locales.
- **Three more small i18n gaps closed** (self-audit, T566/T567/T568):
  the calendar panel's month/year heading (`Tools → Calendar…`) now
  translates the month name instead of always showing English
  (`locales/calendar.yml`); byte sizes (`16.0 KiB`) now use a `,`
  decimal separator for the locales that conventionally write it that
  way (`de`/`es`/`fr`/`pl`/`pt`/`ru`); and Find/Replace's toggle hint
  ("Alt C case / Alt R regex") is translated, matching the sibling
  DB-workbench hint next to it.
- **DB workbench and AI-provider "remember this" credentials now persist
  on Windows too** (found by a codebase self-audit, T548): the OS-keyring
  backend was already implemented for macOS/Linux, but the `keyring`
  crate's Windows Credential Manager support was never turned on — a
  Windows user opting into "remember password"/a saved API key silently
  got prompted every time regardless. Fixed by enabling the feature; the
  same code path macOS already used handles Windows too.
- **8 demo GIFs** (improvement plan T406) under `docs/demos/`, embedded
  (the overview tour) in the README's `## Demos` section: an overview
  tour, the command palette, multi-cursor editing, git hunk staging, the
  DB workbench, Org-roam, the interactive table editor, and syntax
  highlighting — each a real recorded terminal session against
  `tui/examples/demo-workspace/`. Regenerate with `scripts/render-demos.sh`
  (real VHS, needs a headless-capable browser) or the new
  `scripts/render-demos-lite.sh` (no browser at all — a real pty, a
  hand-written asciicast recorder, and `agg` for the GIF encode; see its
  own header and `tasks.md`'s T406 entry for why it exists and what it
  found along the way).
- **`git.stage_hunk`/`git.unstage_hunk`/`org.link.follow`/
  `roam.backlinks`/`roam.graph`/`view.theme_edit` in the Command
  Palette** (found while scripting the demo GIFs above, T406): all six
  had a menu item but no Command Palette entry and (all but the last)
  no keybinding in any keymap — `org.link.follow` in particular carried
  only an Emacs-keymap `C-c C-o` chord, unreachable under every other
  keymap including the default. `>Stage Hunk`, `>Follow Link`, etc. now
  work.
- **Multi-root LSP workspaces** (improvement plan T123f): `initialize` now
  sends every open workspace folder (`workspaceFolders`), not just one
  `rootUri` — a server sees the whole workspace, not only its first
  folder. Adding a folder to the workspace after startup now notifies any
  already-running server that asked to hear about it
  (`workspace/didChangeWorkspaceFolders`). Closes the last open item from
  the T123 LSP audit. See `crates/vix-lsp/spec/index.md`.
- **Multiple LSP servers per file** (improvement plan T123b): a file can
  now be handled by more than one configured server at once — e.g. a
  type-checker plus a separate linter both watching `.rs`. Document sync
  and most per-document requests (hover, go to definition, references,
  completion, code actions, formatting, rename, and more) fan out to
  every matching server; diagnostics from different servers for the same
  file now coexist instead of one clobbering the other. A handful of
  requests that continue one specific server's earlier response
  (completion-item resolve, executing a code action's command,
  call-hierarchy) still target only the first matching server — a
  documented limitation, not a regression, when more than one server
  handles the same file and that specific feature is in use. See
  `crates/vix-lsp/spec/index.md`.
- **LSP semantic tokens** (improvement plan T123a): a server's
  `textDocument/semanticTokens/full` response now feeds the syntax
  highlighting layer alongside (and on top of, where they overlap)
  Tree-sitter highlighting — including for grammars with no bundled
  Tree-sitter query at all, where semantic tokens are now the only
  source of highlighting. Mapped onto the 4 syntax color slots every
  theme already defines (`comment`/`keyword`/`number`/`string`); a token
  type with no mapping is silently skipped rather than shown unstyled or
  erroring. Requested once a server's `initialize` response advertises
  `semanticTokensProvider`, and re-requested whenever the active buffer's
  content changes.
- **LSP pull diagnostics and `$/progress`** (improvement plan T123d):
  opening the Problems panel now also pulls a fresh `workspace/diagnostic`
  report from every running server, so it reflects a server's whole-project
  analysis instead of only files that happened to be opened; a server's
  `$/progress` update (e.g. an initial index build) now shows as a status
  message instead of nothing.
- **LSP server crash recovery** (improvement plan T123c): a crashed
  language server for a file that was already open used to just go
  silently dead until you closed and reopened it. It now respawns
  automatically (up to 3 consecutive attempts since it last stayed up for
  30 seconds — a real crash loop gets 3 tries, then a message instead of
  respawning forever) and replays `didOpen` for every file that was open
  on it, with each file's current content.
- **LSP `prepareRename` and `relatedInformation`** (improvement plan
  T123e): renaming now confirms with the server first — a position it
  says can't be renamed shows a status message instead of opening a
  prompt that would only fail, and a server-supplied placeholder seeds
  the prompt when one is given (falls back to the previous word-under-
  cursor guess for servers with no `prepareRename` support). A
  diagnostic's secondary locations (`relatedInformation`, e.g. "previous
  definition here") now show as their own navigable rows in the Problems
  panel, right after the diagnostic they belong to, instead of being
  silently dropped.
- **Three new AI features** (improvement plan T125), all explicit-invoke
  only: **Edit Selection with Instruction…** (AI menu) prompts for
  free-text and applies it to the selection, always as a reviewable diff
  regardless of `ai_diff_review`; **Generate Doc Comment** (AI menu)
  writes a doc comment for the symbol under the cursor and inserts it just
  above; **Generate Commit Message** (Git panel, `g`) runs the staged diff
  through the AI and pre-fills the commit prompt with the reply — it only
  fills the message box, it never commits on its own. All work on either
  AI path (the CLI default or T124's HTTP providers).
- **Direct HTTP AI providers** (improvement plan T124): a new `vix-ai-core`
  crate adds Anthropic, OpenAI-compatible, and Ollama clients as an
  opt-in alternative to the CLI shell-out every AI feature (the chat
  panel, the AI menu's Summarize/Explain/Define/Annotate/Improve, and the
  DB workbench's assistant) has always used — set `ai_provider` to
  `"anthropic"`/`"openai"`/`"ollama"` (new settings, alongside `ai_endpoint`/
  `ai_model`/`ai_api_key_command`); `"cli"` (unchanged) stays the default,
  so nobody's existing setup changes. The API key resolves through the
  same command-then-keyring waterfall the DB workbench already uses for
  database passwords. See `crates/vix-ai-core/spec/index.md`.
- **TUI snapshot test harness** (`tui/tests/snapshots.rs`, improvement plan T004):
  boots the real `App` against a ratatui `TestBackend`, drives it with
  scripted key events, and compares the rendered frame to a golden text file
  with `insta::assert_snapshot!`. New "Snapshot" test layer documented in
  `spec/test/index.md` (writing + reviewing snapshots) and
  `agents/conventions.md`.
- **9 more TUI snapshot scenarios** (improvement plan T005): welcome screen,
  an opened Rust file, File menu open, find bar with matches, the git
  changes panel, the table editor, the F1 keyboard-shortcut overlay, zen
  mode, and a non-default theme — 12 golden screens total.
- **Benchmark baselines** (improvement plan T006): widened `tui/benches/` to the
  plan's spec'd scenarios — opening/highlighting a ~100 MB and ~5 MB file, a
  10k-operation random insert/delete burst, and workspace search over a
  10k-file tree — and published the numbers in a new
  `docs/performance/index.md`. New `[profile.bench]` so `cargo bench` no
  longer silently inherits the size-optimized, slow-to-link release profile.
- **4 more fuzz targets** (improvement plan T007): `query_replace`
  (`vix-find-panel` search/replace), `tabular_convert` (the shared CSV/TSV/JSON
  core), `structured_convert` (JSON⇄YAML/TOML), `macro_tokens` (`vix-macros`
  token decoding) — 10 targets total. Each ran a full 10 minutes clean, up to
  75M executions; no bugs found in Vix's own code.
- **CI binary-size tracking** (improvement plan T008): GitHub gets a
  `binary-size` job that measures the stripped release binary on every push,
  caches `main`'s size for comparison, and posts a sticky PR comment with the
  size and delta; GitLab logs the same measurement to the job output.
- **`AI_STATEMENT.md`**: how AI-authored work on this project is disclosed
  (commit trailers, session links), what bar it has to clear (the same
  spec-driven workflow and gate as anything else), and what an AI agent is —
  and isn't — pre-authorized to do without asking first: `cargo publish`,
  and (added the same day) judging on its own that a specific release is
  ready to do that for — neither extends to cutting a version-tag release
  or creating a GitHub/GitLab/Codeberg Release. Linked from `README.md`,
  `AGENTS.md`, `docs/index.md`, and `spec/ci/index.md`.
- **Scripting design spec** (improvement plan T101, `crates/vix-script/spec/index.md`):
  Rhai as the engine, script discovery (`~/.config/vix/scripts/*.rhai` and
  project `.vix/scripts/`), the API v1 surface (register command, bind key,
  buffer/selection get/set, prompt, message), error handling, and
  sandboxing. Design-only — the `vix-script` crate itself is a documented
  no-op behind a new default-on `scripting` feature; the engine and host
  wiring land in T102+.
- **Modal-editing design spec** (improvement plan T111, `crates/vix-modal/spec/index.md`):
  audits the current Vi/Spacemacs `vim_normal_key` binding table (only
  `gg`/`dd`/`yy` compose; no counts, registers, Visual mode, dot-repeat, or
  text objects) and designs the v1 replacement — a `Mode` enum, pure
  motion functions, `d`/`c`/`y` composing with any motion/text
  object/Visual selection, counts, unnamed + named a–z registers,
  keystroke-replay dot-repeat, and delimiter-based text objects — with an
  explicit cut line (no ex commands, no macro-via-`q`, no Visual Block, no
  WORD motions). Design-only — the `vix-modal` crate itself is a
  documented no-op, added as a plain workspace dependency; the mode
  engine, motions, operators, and text objects land in T112–T115.
- **`vix-script` engine core** (improvement plan T102): the Rhai engine
  wrapper, `.rhai` script discovery, and the full API v1 surface
  (`register_command`, `bind_key`, buffer/selection/cursor get/set,
  `prompt`, `message`/`error`) — implemented, unit-tested against a mock
  host, and host-agnostic (no `App`, no terminal). Resource limits (10M
  operations, expression/statement depth 64, 1M-char strings, 100k-element
  arrays/maps) catch a runaway script deterministically.
- **`vix-script` host wiring** (improvement plan T103): scripts under
  `Settings::scripts_dir()` and `<workspace root>/.vix/scripts/` now load
  at startup and on a new `script.reload` action; registered commands are
  namespaced `script:<script-stem>:<id>` into the command palette
  (verbatim labels) and listed by a new Tools → Scripts → Run… chooser
  overlay (`script.run`); running one applies its effects to the active
  buffer through the same `set_content`/`paste_text` paths a real edit or
  paste uses (one undo step, blocked on a read-only buffer); a script's
  `prompt()` opens a real single-line prompt and answering it re-invokes
  the handler; `message`/`error` reach the message drawer, and a load or
  runtime error is reported there too, never a crash.
- **Keybinding registry design spec** (improvement plan T104,
  `crates/vix-keybindings/spec/index.md`): T104 set out to wire `vix-
  script`'s already-recorded `bind_key` requests into "the existing
  keymap-model override layer" — an audit found no such layer exists, so
  this designs it instead: a `Binding{key_token, action_id}` schema
  shared by every built-in binding (across all 10 keymap ids) and every
  override (a new persisted `keybindings.toml`, plus scripts), one new
  `on_key` choke point, and conflict handling (two overrides on the same
  key are both rejected; an override shadowing a built-in is allowed but
  reported once). Design-only — the `vix-keybindings` crate itself is a
  documented no-op; the registry and every keymap's conversion land in
  T104a–T104j, one keymap per task.
- **Keybinding registry: Emacs converted** (improvement plan T104a):
  `emacs_key` and its five chord-continuation handlers now dispatch
  through the new `vix-keybindings` registry instead of hardcoded
  `match`es and five ad hoc `EMACS_CTRL_*` consts. Fixed a real,
  pre-existing bug found while converting: the old `EMACS_CTRL_X` const
  (used only for the which-key popup and F1 help, never actual dispatch)
  had drifted from the real `C-x` chord handler — it named a `"buffers"`
  action that didn't exist, and was missing bindings the real handler
  accepted. The Emacs keymap's top-level Ctrl and Meta bindings now also
  appear in the F1 help overlay for the first time (previously only the
  chord tables did). Zero other intended behavior change.
- **Keybinding registry: Vi and Spacemacs converted** (improvement plan
  T104b): `vim_normal_key` (shared by both keymaps) now dispatches
  through `vix-keybindings` instead of its own hardcoded `match`; 6 new
  `vim.*` action ids (`vim.insert`/`append`/`append_end`/
  `insert_line_start`/`open_below`/`open_above`) give the Insert-mode-
  entry keys (`i`/`a`/`A`/`I`/`o`/`O`) real names. Spacemacs's own
  `SPC`-leader is converted too, via a new `lookup_sequence` query for
  leader-style multi-character sequences (its matching algorithm — exact/
  prefix/neither over whole typed sequences — doesn't fit the chord-depth
  shape Emacs's `C-x`/`C-c` families used). Zero intended behavior change.
- **Keybinding registry: VS Code converted** (improvement plan T104c):
  `vscode_ctrl_key` now dispatches through `vix-keybindings` too — one
  shared table for both `vscode-macos` and `vscode-windows`. VS Code's
  bindings also appear in the F1 help overlay for the first time (a new
  `vscode_key_display` renders stacked modifiers, e.g. `Ctrl Shift P`).
  Zero intended behavior change, including for the one real subtlety
  found converting it: `Ctrl+Shift+<letter>` is disambiguated from plain
  `Ctrl+<letter>` via the Shift modifier bit (not letter case, since a
  terminal can report the former as a lowercase letter with the bit set)
  — a new `vscode_ctrl_token` encodes that explicitly rather than relying
  on the shared token encoder's usual "Shift implicit in an uppercase
  char" assumption.
- **Keybinding registry: `IntelliJ` converted** (improvement plan T104d):
  `intellij_key` now dispatches through `vix-keybindings` too — but,
  unlike VS Code, `intellij-macos` and `intellij-windows` are two
  genuinely different tables (the "go to" family alone uses different
  keys per platform). `IntelliJ`'s bindings also appear in the F1 help
  overlay for the first time (the VS Code display helper is now shared,
  renamed `modifier_token_display`). A real, pre-existing bug found and
  fixed along the way: an integration test used the wrong IntelliJ
  keymap ids and had silently been testing the Apple keymap's fallback
  instead. Zero other intended behavior change — including a genuine
  quirk in the original dispatch preserved on purpose: `Ctrl+Shift+N`
  (macOS) and `Ctrl+Shift+G` (Windows) were never actually distinct from
  their plain counterparts, and still aren't.
- **Keybinding registry: Eclipse converted** (improvement plan T104e):
  `eclipse_key` now dispatches through `vix-keybindings` too — one flat
  table, no schema change needed. Eclipse's bindings also appear in the
  F1 help overlay for the first time (folded into the shared
  `modifier_token_display` match arm). The one real subtlety: Eclipse's
  original dispatch has a binding that isn't a `Ctrl` chord at all
  (`Alt+/`, word completion), examined only when `Ctrl` is *not* held —
  so `Ctrl+Alt+/` falls through to plain `Ctrl+/`'s action (toggle
  comment), preserved exactly rather than "fixed." Zero intended behavior
  change.
- **Keybinding registry: Sublime Text converted** (improvement plan
  T104f): `sublime_key` now dispatches through `vix-keybindings` too —
  one flat table, no schema change needed, and no new subtlety beyond
  the by-now-familiar Shift-modifier-bit token encoding VS Code/
  `IntelliJ`/Eclipse already needed. Sublime's bindings also appear in
  the F1 help overlay for the first time. Zero intended behavior change.
- **Keybinding registry: Apple converted, all 10 keymap ids now
  exhaustive** (improvement plan T104g): `apple_ctrl_key` now dispatches
  through `vix-keybindings` too, mixing Shift-guarded and Shift-agnostic
  letters in one table for the first time (the Shift-agnostic ones get an
  explicit duplicate row, same technique `IntelliJ`'s conversion used).
  `global_shared_key` — called identically by every keymap, not itself
  keyed on one — is now backed by a new keymap-agnostic `SHARED` binding
  list for its unconditional bindings (`Ctrl+Space`, `Ctrl+Tab`/
  `BackTab`, `Alt+Left`/`Right`/`j`, the F-keys); the menu-mnemonic lookup
  and 6 focus-gated bindings (extend/shrink selection, move/column-select
  lines, next/prev search selection) stay host-side, since `App::focus`
  is runtime state a static table can't express. The F1 help overlay now
  also shows Apple's bindings and, for the first time, the shared
  bindings every keymap gets regardless of which one is active. Zero
  intended behavior change.
- **Persisted key binding overrides: file format and round trip**
  (improvement plan T104h): a new `Settings::keybindings_path()`
  (`<config dir>/keybindings.toml`, mirroring `macros_path()`) and
  `vix-keybindings::user_bindings` (`UserBinding`, `load`, `upsert`) —
  the `macros.toml` pattern copied verbatim, `upsert` keyed on
  `key_token`. Not wired into anything yet — no dispatch, no conflict
  checking, no `App` changes at all — just the format and the round
  trip; that wiring is T104i/T104j.
- **Key binding overrides now actually apply** (improvement plan T104i):
  `keybindings.toml` entries are resolved against the active keymap's
  built-ins and each other at startup (and via a new Tools → Reload
  Keybindings / `keybindings.reload` action), then take priority over
  every keymap's own dispatch through a single new `on_key` choke point.
  Two overrides claiming the same key are both rejected with an error
  message naming the token and every source; an override that also
  happens to claim a key a built-in binding already owns still wins, but
  is reported once so the built-in's silence isn't a surprise. Script
  `bind_key` requests don't feed into this yet (T104j).
- **Script key bindings now actually fire — the `vix-keybindings` epic
  is complete** (improvement plan T104j): a loaded script's `bind_key`
  requests are resolved into the very same choke point `keybindings.toml`
  overrides use, so a script can genuinely rebind a key, and two
  overrides claiming the same key are rejected together regardless of
  whether they came from a script, `keybindings.toml`, or both.
  `script.reload` now also refreshes key overrides, alongside the
  existing `keybindings.reload`. This is the scripting engine's original
  "wire key bindings into the real keymap" promise from `vix-script`'s
  own spec, finally kept.
- **6 sample scripts + a scripting guide** (improvement plan T105):
  `tui/examples/scripts/*.rhai` — wrap-selection-in-markdown-link,
  insert-file-header, title-case-line, dedupe-selection,
  timestamp-signature, open-scratch-with-template — each verified against
  the real `vix-script` runtime, plus `docs/scripting/index.md`
  documenting the full API. A new `now() -> String` script function
  (today's date) — v1 had no clock at all, and the timestamp sample
  needed one. `docs/keybindings/index.md` also gained an "Overrides"
  section documenting `keybindings.toml`, previously undocumented outside
  the specs.
- **Keybinding editor** (improvement plan T204): **Vix → Keybindings…**
  opens a searchable, sortable table of the active keymap's effective
  bindings, tagged `[user]`/`[script: name]` when overridden. Enter opens
  a prompt to type the replacement key as text and rebind; Delete resets
  a user override back to its default. New `vix-keybinding-editor-panel`
  crate; `vix_keybindings::user_bindings::remove` (the reset primitive,
  alongside the existing `load`/`upsert`).
- **`SECURITY.md`** (improvement plan T131): how to report a vulnerability
  privately, supported-version policy, and what's deliberately out of
  scope (the HTTP client's intentional no-SSRF-guard design, and a known
  `vix-db` streaming-session edge case) — previously only in internal
  notes, now public. Linked from `README.md`/`index.md` and `AGENTS.md`.
- **Script trust prompt** (improvement plan T132): a workspace's
  `.vix/scripts/` scripts no longer run automatically the first time it's
  opened — a one-time prompt asks to trust and run them, remembered per
  workspace. Global scripts (`Settings::scripts_dir()`) are unaffected. A
  declined workspace isn't locked out: `Tools → Scripts → Reload` always
  re-asks.
- **A real action catalog for F1 help and the palette** (improvement plan
  T147): 157 action ids titled nowhere at all (no menu item, no
  `palette::COMMANDS` entry — bare editor primitives like `cursor_down`,
  Org/roam/project/tools actions, …) previously showed their raw id in F1
  help and were entirely unreachable from the command palette's `>`
  Commands mode — now titled and searchable via a new `vix-action-catalog`
  crate, translated into every core locale.
  `vix-keyboard-shortcut-panel::ROWS` shrank from 17 hand-curated rows
  (several of which could show the wrong binding — several keymaps don't
  actually bind `Ctrl P` to the command palette, for instance) to 3
  purely-informational rows nothing else can supply (`F10`/menu mnemonics,
  `F1`, `Mouse`); every real binding now comes from the menu, `SHARED`, or
  the active keymap's own tables.
- **Full i18n coverage for the 14 core locales** (improvement plan
  T148): Spanish, French, German, Welsh, Irish, Scottish Gaelic, Polish,
  Portuguese, Russian, Arabic, Hindi, Bengali, Chinese, and Japanese now
  translate every one of the 2,418 entries in `locales/` (100%, up from
  ~70%) — 711 previously `en`-only menu items, status messages, prompts,
  and help text backfilled, plus two longstanding entries
  (`msg.workspace_unsafe_root`, `ui.db_field_sslmode`) that had been
  showing the *wrong* message's translations under their key, now
  showing their own. `tui/tests/i18n_keys.rs` gained a per-locale coverage
  report and a regression-proof floor for all 14. `locales/app.yml`
  also split into one file per key namespace (`menu.yml`, `status.yml`,
  `ui.yml`, `action.yml`, `cmd.yml`, `msg.yml`, `prompt.yml`, `help.yml`,
  `misc.yml`) so a translation change is a small, readable diff instead
  of a multi-thousand-line one.
- **2 new bundled themes** (improvement plan T203): Catppuccin Mocha, and
  High Contrast — a WCAG AA theme (every text color at least 11:1 against
  its pure-black background, well past the 4.5:1 minimum). Solarized Dark,
  Solarized Light, and Tokyo Night were already bundled; all five now have
  regression tests pinning their color values.
- **Trash on delete** (improvement plan T209): the file explorer's `Delete`
  now moves the selection to the OS trash / Recycle Bin by default,
  undoable from there, instead of removing it outright. New
  `explorer_delete` setting (`"trash"`, the default, or `"hard"` for the
  previous no-undo behavior; an unrecognized value falls back to
  `"trash"`). The confirmation prompt's wording says which will happen.
- **CLI surface** (improvement plan T208): `vix --diff OLD NEW` opens a
  read-only diff of two files directly — the shape a `git difftool`
  driver invokes with (`docs/cli/index.md` has the config snippet);
  `vix -` reads standard input into an unsaved scratch buffer; `vix
  --version --json` prints `{"name","version"}` for tooling. `git
  mergetool` needs no new flag — Vix's existing conflict tool already
  resolves conflict markers in a normally-opened file.
- **Theme editor** (improvement plan T202): **View → Edit Theme…** lists a
  theme's 15 color slots, reuses the existing X11 color picker to choose
  each one's new color, applies every change live, and Save As
  (`Ctrl+S`) writes the result to `~/.config/vix/themes/<name>.json` and
  makes it the active theme. `Esc` without saving reverts to the theme
  that was active before you opened the editor.
- **New Snippet from Selection** (improvement plan T205): **Tools → New
  Snippet from Selection…** captures the active selection and prompts for
  a prefix, saved to `~/.config/vix/global/snippets/snippets.json` as a
  snippet with that prefix as both its name and its expansion prefix (an
  existing prefix is overwritten). No-op with a status message when
  there's no selection. Snippet tabstops (`$1`/`${2:placeholder}`) were
  already fully implemented; T205's scope narrowed to this one
  create-from-selection flow rather than a full editor for existing
  snippets, whose fields still take a JSON-file edit.
- **Coverage gutter** (improvement plan T210): **Tools → Load Coverage
  File…** parses an LCOV or Cobertura XML report (new `vix-coverage`
  crate) and colors the gutter green/red/yellow for covered/uncovered/
  partially-covered lines, reusing the git diff gutter's mark mechanism —
  the two share that one gutter column, so only one shows per buffer at a
  time. **Tools → Toggle Coverage Gutter** shows/hides the loaded report
  without re-parsing. New `coverage_path` setting pre-fills the Load
  Coverage File… prompt. Vix visualizes an existing report; it doesn't
  generate one.
- **Markdown preview scroll-sync + table of contents** (improvement plan
  T206): **Tools → Markdown Preview** now opens scrolled to wherever the
  cursor was in the source buffer instead of always at the top; pressing
  `t` inside the preview opens a table of contents of the document's
  headings (`Enter` jumps the preview there, `Esc` closes just the TOC).
- **Editable workspace search results ("wgrep"-style)** (improvement plan
  T211): **Alt+E** in workspace search turns the hit list into a real,
  editable buffer (one line per hit, `path:line: text`) instead of a
  read-only list. Editing a line and saving (`Ctrl+S`) writes that edit
  back to its source file at the recorded position; deleting a line skips
  that hit. Saving previews a summary ("N edits in M files") before
  writing — the same confirm step search-and-replace already uses. Not
  available for a static results list (go-to-definition, diagnostics, …).
- **Git history browsing** (improvement plan T207): **Git → Log** gains
  three interactive views alongside the existing streamed-to-the-dock ones
  — **Browse Log…** (a commit list, `Enter` opens the highlighted commit's
  diff in a read-only tab), **File History** (the same list scoped to the
  active file via `git log --follow`), and **Open File at Revision…**
  (prompts for a branch/tag/commit and opens the active file's content
  there, read-only, titled `file @ abbrev`). All three are read-only —
  none of them write anything.
- **Structural search & replace** (improvement plan T201): **Edit →
  Structural Replace…** matches by structure instead of regex — a pattern
  like `if $COND { $$BODY }` matches any `if` statement regardless of
  formatting, with `$X` capturing one token (or a whole bracketed group)
  and `$$X` capturing a run of tokens (a whole argument list, a whole
  block's body). Step through matches exactly like interactive
  query-replace (`y`/`n`/`!`/`q`), scoped to the active selection when one
  exists. **Edit → Structural Replace in Workspace…** does the same search
  across every file and previews a summary before writing, reusing the
  same confirm step workspace search-and-replace already uses. New
  `vix-structural-replace` crate: a token/bracket-based matcher, not
  tree-sitter (see its spec for why).
- **Docs coverage audit** (improvement plan T302): `scripts/docs-coverage`
  lists crates with no detected `docs/` coverage into `docs/coverage.md`
  (currently 38), for the next docs passes (T303/T304) to work through.
  Dev tooling only — no user-facing change.
- **mdBook documentation site** (improvement plan T301): `book.toml` +
  `docs/SUMMARY.md` organize the existing `docs/` pages (no files moved)
  into Getting Started / Guides / Features / Reference / Contributing.
  New GitHub CI jobs build the book on every push and deploy it to
  GitHub Pages from `main` (enabling Pages itself is a one-time repo
  setting, done separately from this change).
- **Generated reference docs** (improvement plan T305): `cargo run
  --example list_commands -- --write` (re)generates
  `docs/reference/actions.md` (every dispatchable action id, resolved
  title, and source), `docs/reference/settings.md` (every `Settings`
  field: key, type, default, description), and one
  `docs/reference/keybindings-<keymap>.md` per keymap plus a shared-
  bindings page — all read straight from the real menu/palette/catalog/
  settings/keybindings data, so they can't drift. All three forges (and
  `scripts/check`) now regenerate and `git diff --exit-code` these pages
  as part of the gate.
- **Migration guides and comparison matrix** (improvement plan T308): new
  `docs/for-helix-users/index.md`, honest about what genuinely differs
  (Vix has no Helix-style selection-first modal). Corrected two real
  inaccuracies in the existing `docs/for-visual-studio-code-users/index.md`
  (a claimed `Alt+Up`/`Alt+Down` move-line binding that doesn't exist;
  `Ctrl+Shift+K` cuts a line rather than deleting it) and added the
  honest gaps it was missing (no `Ctrl+D` incremental multi-select, no
  `F5` one-key debug start). `docs/compare/index.md` rewritten into a
  13-row feature-parity matrix against Vim, Helix, Micro, and Zed.
- **Man page** (improvement plan T307): `man vix` works wherever Vix was
  installed via a package manager. Generated from the real CLI flag
  definitions (`cargo run --example generate_man`, `clap_mangen`), so it
  can't drift from `--help`; bundled into every release archive and
  installer.
- **Getting-started guide** (improvement plan T306): new
  `docs/getting-started/index.md` — every real install path (Homebrew,
  the shell/PowerShell installer scripts, npm, direct GitHub Release
  downloads, and building from source; none of the first four had any
  end-user-facing documentation before this), first launch, and "the 10
  things to learn first." Linked from `index.md`'s top.
- **Docs coverage filled** (improvement plan T303/T304): all 38 crates
  `docs-coverage` (T302) found lacking a docs page now have one —
  `scripts/docs-coverage` reports zero gaps. New pages: Surround
  (`docs/affix`), Align, Clipboard, Clock, Convert (the whole
  Tools → Convert family), Emmet, HTML Character Picker, HTTP Client,
  Matching Tag (`docs/tags`), Persistent Undo (`docs/undo-store`), Roam,
  Tools (the small single-purpose Tools-menu utilities), Welcome Panel,
  and X11 Color Picker. `docs/calendar-panel/index.md` was also
  corrected — it had gone stale describing date/time strings that moved
  to the new Clock box.
- **Demo workspace** (improvement plan T501): `tui/examples/demo-workspace/`,
  a small realistic project (Rust + Python + Markdown sources with real
  TODO/FIXME bugs, `tasks.toml`, an `.http` file against httpbin.org,
  three linked Org-roam notes plus a dailies entry, `data/*.csv|tsv`, and
  a seeded `demo.sqlite` with its seed SQL and a regenerate script) for
  the written tutorials and VHS demo tapes (T404–T406) to open and run
  against. Excluded from the workspace build via a root `Cargo.toml`
  entry; ~76 KB total.
- **`vix-tutor` spec** (improvement plan T401): the design for an
  interactive, in-editor tutorial — `vimtutor`-style, but each chapter's
  lesson is a real, freely-editable Vix buffer, with cheap textual
  progress checks against what the learner typed rather than a scripted
  walkthrough. Launches via `vix --tutor` or **Help → Tutorial** (both
  land in T402). Design-only for now, matching `vix-modal`'s T111
  precedent: an empty crate plus this spec, no functional code yet.
- **`vix-tutor` engine + chapter 1** (improvement plan T402): `vix --tutor`
  and **Help → Tutorial** now really work. Every chapter's starter text is
  copied into a fresh `vix-tutor-<pid>` working directory and opened as an
  ordinary, freely-editable tab; **Tutorial: Next/Previous/Restart
  Chapter** navigate and reset it. Chapter 1, "Moving Around," has three
  text-only progress checks (deliberately not cursor-position checks — see
  the spec for why) that re-run after every keystroke and show live as
  `N/3` in the status bar. Chapters 2–6 are T403.
- **`vix-tutor` chapters 2–6** (improvement plan T403): Editing Basics,
  Find & Replace, Multi-Cursor & Selection, Files/Tabs/Palette, and Git
  Basics — all six chapters in `tasks.md`'s T402/T403 list are real now.
  Found and fixed a real class of bug along the way: a check written as a
  bare `!text.contains("word")` can never pass when that chapter's own
  instructions use the same word (they usually do, describing the task) —
  every check now matches an exact original line/block, or checks a
  specific line's start/end, instead (see the spec's new note on this).
- **Written tutorials, all ten** (improvement plan T404/T405): new
  `docs/tutorials/01`–`10`, a full guided series — Your First Session,
  Editing Power Techniques, Find & Replace and Multi-Cursor, The Git
  Workflow, Setting Up LSP, Org Mode & Roam, The DB Workbench, HTTP
  Client & Tools Suite, Make Vix Yours, and Debugging with DAP — each
  grounded in the real crate specs/menu source and worked against the new
  demo workspace's real files (T501). Written independently by ten
  parallel passes, each required to verify every command/menu
  path/keybinding against the real repo rather than assume; between them
  they found and fixed nine small pre-existing doc/spec drifts along the
  way (stale menu paths in `docs/menus/index.md`, `docs/git-panel/index.md`,
  `crates/vix-case/spec/index.md`, `crates/vix-theme-editor-panel/spec/
  index.md`, and this repo's own new `tui/examples/demo-workspace/README.md`;
  a wrong default in `docs/language-server-protocol/index.md`; a
  self-contradicting "not yet ported" paragraph in `crates/vix-db/spec/
  index.md`; a stale single-prompt description of Org Capture in
  `docs/org/index.md`; and a stale "Base16…" submenu claim in
  `docs/themes/index.md`). New `# Tutorials` section in `docs/SUMMARY.md`.
  Also fixes a real, reproducible test flake found in the process: every
  `vix --tutor` session shared one `vix-tutor-<pid>` temp directory, since
  `cargo test` runs every test as a thread within one process (identical
  `std::process::id()` across all of them) — now disambiguated with a
  per-session counter, `vix-tutor-<pid>-<n>`.
- **VHS demo tapes, partial** (improvement plan T406): new
  `docs/demos/*.tape` — 8 [VHS](https://github.com/charmbracelet/vhs)
  scripts (overview tour, command palette, multi-cursor, git hunk
  staging, the DB workbench, Org-roam, the table editor, themes), every
  command/menu path grounded against the real repo and confirmed with
  `vhs validate`, plus `scripts/render-demos.sh` to regenerate the GIFs
  and a new README `## Demos` section. The GIFs themselves are not
  rendered/committed yet — VHS's screenshot-based capture needs a working
  headless Chrome/Chromium, which is not available in every environment;
  see the tape files and `scripts/render-demos.sh` for what's needed to
  finish this once run somewhere that has one.
- **4 library examples, Cargo examples batch 1** (improvement plan T502):
  `render_frame` (a real frame rendered to a ratatui `TestBackend`,
  printed as plain text — the same technique `tui/tests/snapshots.rs` uses),
  `theme_roundtrip` (load a bundled theme, tweak a color, save, reload,
  and confirm the tweak survived), `textops_pipeline` (sort, dedupe, and
  uppercase a real file's lines from the CLI, chaining a real `Editor`
  method pipeline into a pure `vix_case` function), and `macro_replay`
  (parse a `macros.toml`, decode its tokens, and replay them through a
  real `App::on_key` — the exact path the real macro player uses, not a
  separate one). Each ≤ 60 lines; listed in the README `## Examples`
  section.
- **6 more library examples, Cargo examples batch 2** (improvement plan
  T503): `query_search` (searches a directory of files for a pattern via
  `App::search_workspace_to_dock`, the same engine the real UI uses),
  `org_export` (Org → Markdown/HTML via `vix_org::to_markdown`/`to_html`),
  `vcard_parse` (parses Org-contacts, exports to vCard 3.0),
  `lsp_headless` (spawns a language server — a tiny mock, reusing
  `tui/tests/lsp_smoke.rs`'s technique — opens a document, prints its
  diagnostics), `i18n_lookup` (one translation key resolved against all
  15 locales via `t!(key, locale = ...)`), and `calculator_eval`
  (evaluates expressions with the same engine Tools → Calculator uses).
  Found and corrected two real drifts from this task's own description
  in `tasks.md`: `vix-query` (folded into `tui/src/app.rs` by T151) was never
  a directory-search tool — it's the query-*replace* confirm-choice enum
  — so `query_search` targets the real search engine instead; and
  `vix-org-contacts` parses *Org* contacts and exports *to* vCard, with
  no reverse direction, so `vcard_parse` demonstrates that real direction
  rather than a "vCard parser" that doesn't exist. Listed in the README
  `## Examples` section alongside T502's four.
- **Config examples** (improvement plan T504): new `tui/examples/config/` —
  a fully-annotated `config.toml` covering all 63 settings (each with
  its real default value and its own doc comment, cross-checked against
  `docs/reference/settings.md`), a custom `theme.json`, a
  `snippets.json`, and a `macros.toml`. Every file is verified by
  actually round-tripping it through the real loader
  (`Settings::load_from`, `CustomTheme` via `serde_json`,
  `snippets::parse_json`, `vix_macros::load`/`decode`), not just
  hand-typed. Caught a real TOML gotcha while verifying `config.toml`:
  a `[[array-of-tables]]` section silently reparents any scalar `key =
  value` line that follows it into the array item instead of the root
  document, so all three `Vec<Struct>` settings (`lsp_servers`,
  `debug_adapters`, `org_capture_templates`) have to come after every
  plain key, not interleaved in `docs/reference/settings.md`'s own
  field order.
- **Examples run in CI** (improvement plan T505, closes Run F): all
  three forges (`.github/workflows/ci.yml`, `.gitlab-ci.yml`,
  `.forgejo/workflows/ci.yml`) and `scripts/check` now actually *run*
  five headless examples (`list_commands`, `headless_edit`,
  `render_frame`, `textops_pipeline`, `query_search`) after `cargo
  test`, not just compile them (`cargo build --workspace --all-targets`
  already did that). Found and fixed a real pre-existing drift while
  touching it: `spec/ci/index.md`'s gate list said "seven" steps but
  `scripts/check` already ran eight — T307's man-page-current? check
  had never been added to the spec. Now nine, with this task's own
  addition.
- **Modal-editing engine, first slice** (improvement plan T112): new
  `vix_modal::Mode` (Normal/Insert/Visual/Visual Line) and a new
  `Settings::modal_engine` flag (default off). With the flag on, the Vi and
  Spacemacs keymaps gain real `v`/`V` Visual/Visual Line entry, `h j k l`/
  arrow-key selection extending, and `Esc` to return to Normal, shown live
  in the status bar — reusing the editor's existing native shift-selection
  mechanism rather than hand-tracking an anchor. Everything else keeps
  running through the existing `vim_normal_key` table unchanged; T113–T115
  progressively move more of it onto the new engine. See
  `crates/vix-modal/spec/index.md` for the full v1 design.
- **Modal-editing engine, motions + counts** (improvement plan T113): with
  `Settings::modal_engine` on, Normal mode in the Vi/Spacemacs keymaps now
  has real `h j k l w b e 0 ^ $ gg G { } ( ) f t F T` motions and a numeric
  count prefix (`3w`, `5j`, `2gg`, …) — the old table had neither (no counts
  at all, `0`/`^` conflated into one toggle, `h`/`l` crossing line
  boundaries). `d`/`c`/`y`/`x`/`p` are unaffected, still the old table's
  (T114's job).
- **Modal-editing engine, operators + registers** (improvement plan T114):
  with `Settings::modal_engine` on, `d`/`c`/`y` now compose with any T113
  motion (`dw`, `de`, `d}`, `dgg`, `df.`, …), `x` is real sugar for `d` +
  one right motion, `dd`/`cc`/`yy` act on the whole current line, and
  `p`/`P` paste a register — inline or as a whole line depending on how it
  was written. `"{a-z}` selects a named register for the next operator or
  paste; otherwise it's the unnamed register, still the same
  `vix_clipboard` every other keymap's Cut/Copy/Paste already uses. `2d3w`
  deletes 6 words — a count before the operator and before the motion
  multiply.
- **Modal-editing engine, text objects + dot-repeat, on by default**
  (improvement plan T115, closing the T112–T115 arc): `i`/`a` + `w`, a
  bracket pair (`(`/`)`/`b`, `{`/`}`/`B`, `[`/`]`, `<`/`>`), or a quote
  (`"`/`'`/`` ` ``) now compose with `d`/`c`/`y` (`diw`, `daw`, `di(`,
  `da"`, …). `.` repeats the last real change — `d{motion}`, a text object,
  or `p`/`P` — with `{count}.` overriding its recorded count.
  **`Settings::modal_engine` is now on by default** for the Vi and
  Spacemacs keymaps (previously opt-in while the engine was still landing
  in slices); turn it off in Settings to fall back to the original binding
  table. See `docs/for-vim-users/index.md`'s updated "Where Vim still wins"
  for exactly what's still not implemented (Visual Block, WORD motions,
  `cw`'s "acts like `ce`" quirk, and a few others).

### Changed

- **Minimal release workflow** can be run by hand (`workflow_dispatch`) as a dry run: it
  builds and packages the archives but attaches nothing unless run for a tag.

- **YAML library** (security): the deprecated `serde_yaml` (and its unmaintained
  `unsafe-libyaml`) is replaced by the maintained drop-in `serde_norway`, so the
  `RUSTSEC-2024-0449` ignore in `deny.toml` is gone.


- **Bool fields on `Settings` and `App` are grouped internally**
  (improvement plan T149, now fully done — 7/7 structs): the 32 on/off
  preferences on the `vix-settings` `Settings` struct now live in 11
  small per-topic sub-structs (`settings.gutter.line_numbers`,
  `settings.save.format_on_save`, …) instead of directly on `Settings`.
  **Your `config.toml` is unaffected** — every setting is still the same
  flat top-level key with the same name and default, and a config
  written by any earlier version loads identically (now covered by
  tests). Separately, all of `App`'s own bools are now typed: 15
  UI-surface-visibility bools (`show_explorer`, `show_bottom_dock`,
  `pomodoro_open`, …) are one `App::visible: Visible` bitset; 6
  mutually-exclusive Emacs-keymap chord-prefix bools are one
  `App::emacs_chord: EmacsChord` enum; recording/replaying a keyboard
  macro is one `App::macro_state: MacroState` enum; a pending
  `gg`/register-select in the modal engine is one
  `App::modal_pending: ModalPending` enum; and the last 14
  single-purpose, mutually-independent toggles (`clip_cut`, `overwrite`,
  `suspend_requested`, `git_repo`, `spellcheck`, `calendar_dailies`,
  `should_quit`, …) are one `App::flags: AppFlags` bitset. Only Rust
  code that reads these fields directly (embedders, scripts built
  against the crate) sees the new shapes (`settings.<group>.<field>`,
  `app.visible.contains(Visible::…)`, `app.emacs_chord == EmacsChord::…`,
  `app.macro_state == MacroState::…`,
  `app.modal_pending == ModalPending::…`,
  `app.flags.contains(AppFlags::…)`). See
  `crates/vix-settings/spec/index.md`.
- **Opening a large file no longer blocks on a synchronous parse**
  (improvement plan T121): buffers at or above the existing 50 KB
  async-reparse threshold now route their *initial* Tree-sitter parse
  through the same background worker a post-edit reparse already used,
  instead of parsing synchronously inside `Editor::new`/`Code::new`.
  Opening a 100 MB file dropped from 5.05 s to 14.1 ms
  (`docs/performance/index.md`) — the file is simply plain, unhighlighted
  text for the one or two frames until the background parse lands, exactly
  like the brief window during a large-file edit already worked. Two real,
  previously-latent bugs an edit made *during* that window would have hit
  are fixed as part of this: the pending-parse flag couldn't distinguish
  "generation 0 requested" from "nothing requested yet", and `insert`/
  `remove` would have silently dropped such an edit from the tree
  machinery entirely (see `crates/vix-editor-core/spec/syntax-highlighting/
  index.md` for the detail).
- **Startup no longer waits on `git` before showing the editor**
  (improvement plan T122): measuring cold start (opening this repository
  itself) found `refresh_git` — three `git` subprocesses (repo?/branch/
  status) — was 75–82 ms of it, all spent before the terminal even took
  over the screen; every other startup step was already sub-millisecond.
  `main` now draws the first frame before calling `refresh_git` rather
  than after, so the editor appears immediately and the branch/status
  indicator fills in one frame later instead of blocking everything else.
  Also fixed in passing: `App::new` scanned the custom-themes directory
  twice; now once.

- **LSP depth audit against LSP 3.17** (improvement plan T123): a full
  method-by-method diff found `vix-lsp`/`vix-lsp-core` already implement
  ~28 request/notification methods end-to-end (the spec's own Features
  table had gone stale and listed only 4); document/range formatting, one
  of the task's own suspected gaps, turned out to already be fully wired.
  `crates/vix-lsp/spec/index.md` rewritten and fact-checked against real
  action-id strings, with a new "Known gaps against LSP 3.17" section
  covering eight real, larger gaps filed as follow-up tasks (T123a–T123f)
  rather than implemented now: semantic tokens, one server per
  `language_id` instead of per-buffer, no crash recovery for an
  already-open buffer, pull-based `workspace/diagnostic`, `$/progress`,
  `prepareRename`, `relatedInformation` parsing, and multi-root workspace
  propagation.
- `vix-script` is now a **plain, non-optional** dependency of the root
  `vix` package — T101's `scripting` Cargo feature (`dep:vix-script`,
  default-on) is removed now that T103 has wired it into the App shell's
  core (struct fields, startup, palette, menu, prompt system), the same
  call T111 made for `vix-modal`.
- `deny.toml`: added a dated advisory ignore for RUSTSEC-2026-0249
  (`smartstring`, an unmaintained but mandatory transitive dependency of
  the new `rhai` dependency), matching the existing `paste`/
  RUSTSEC-2024-0436 precedent.

### Fixed

- **Crash on a one-row terminal** (chaos monkey, seed 777215): the editor widget painted
  into a rect that overhung the screen buffer and indexed outside it. It now clips its
  area to the buffer first.

- **Counted messages are grammatical in Arabic, Russian and Polish** (T565): 76
  strings that put a number before a noun (`%{n} wierszy`, `%{n} عنصر`), correct for
  only some counts, now read `Label: N` in those three locales (Rows: 3). A new test
  keeps every counted key that way. Welsh, Irish and Scottish Gaelic still use the
  single form.
- **Crashes the chaos monkey found** (T575): the AI, diff, replace-confirm and
  chooser popups panicked in a terminal narrower than 30 columns or shorter than
  8 rows (`clamp` with `min > max`), as did LSP popups, the About/confirm dialog,
  a drag in a view narrower than its line-number gutter, and the editor's scroll
  step in a very small view. Replace All (and any whole-buffer replacement) to a
  shorter text left the selection and extra carets pointing past the end, which
  crashed the status bar or the next keystroke; multi-cursor typing with a caret
  inside another caret's selection applied an edit at a removed offset.
- **Stage/unstage failures in the Git panel showed a generic "Git
  command failed" with no reason** (found by a codebase self-audit,
  T540): now shows git's own message, matching how a stash/amend
  failure was already reported.
- **A genuine settings-file syntax error (not a missing file — that's
  fine) used to silently reset everything to defaults, with zero
  notification** (found by a codebase self-audit, T537): a real parse
  failure in an existing `config.toml` is now reported once the editor
  starts, instead of quietly losing the theme, keybindings, and every
  other setting.
- **A rejected debugger request (an invalid breakpoint, a step that
  isn't valid in the current state, …) used to just silently do
  nothing** (found by a codebase self-audit, T536): the status line
  now reports the adapter's own reason, mirroring how a failed language
  server request is already reported.
- **The JSON/YAML editor's "not valid JSON or YAML" message now says
  what's actually wrong and where** (found by a codebase self-audit,
  T543): it used to be one static message regardless of the real
  parse failure; now it includes the parser's own line/column detail.
- **Several settings/state saves that happen automatically after an
  action — adding/removing an agenda file, saving a theme selection,
  the command-palette recent-commands list, DB connection/query-history
  persistence, opening the settings file for editing — silently
  discarded a write failure**, unconditionally showing success (found
  by a codebase self-audit, T545): the in-memory change still takes
  effect (nothing is lost this session), but a failure to persist it is
  now reported instead of hidden.
- **Error messages for save/open/revert/rename/delete now name the
  specific file** (found by a codebase self-audit, T539): all five used
  to show only the raw underlying error, e.g. "Save failed: Permission
  denied" with no indication of which file — now "Save failed for
  ~/notes.md: Permission denied." Reverting a file also used to show
  "Open failed," the wrong verb for what actually happened.
- **Following a web/mail link from Org, or copying a table column's sum
  (`C-c +`), could claim "Copied to the clipboard" even when nothing was
  actually copied** (found by a codebase self-audit, T542): both now
  route through the same clipboard path (real clipboard, falling back to
  an in-memory one) the rest of the app already uses, so the claim is
  genuinely true.
- **Spell-check silently doing nothing gave no indication why** (found
  by a codebase self-audit, T541): a missing/corrupt dictionary, or a
  permissions problem reading one, all looked identical to the user —
  zero feedback. Pressing Ctrl+; (spell-suggest) now reports the
  specific reason.
- **A session-save failure on exit (or when switching workspaces) was
  silently discarded**, unlike the adjacent settings-save failure, which
  was already reported (found by a codebase self-audit, T544) — both
  are now reported, and (since exit-time messages can no longer render
  in the already-closed TUI) also printed to stderr so they survive in
  the terminal's scrollback.
- **Org-node: inserting a `#+transclude:` directive for a new node could
  silently fail to create the node's file** (found by a codebase
  self-audit, T518): `node_insert_transclusion` was missing the
  `create_dir_all` call its sibling `roam_insert_link` has, a copy-paste
  drift — it now creates the node's directory first, exactly like every
  other way of creating an Org-roam node.
- **A save that failed both its atomic write and its in-place fallback
  could report the wrong, stale error** (found by a codebase self-audit,
  T535): the reported error always named the *first* (atomic) attempt's
  failure even when the *second* (fallback) attempt failed for an
  unrelated reason — e.g. showing "permission denied creating temp file"
  when the real, final problem was "disk full." The fallback's own error
  is now what's reported (with the atomic one kept alongside, not lost).
- **Editing a git-tracked file, or scrolling with sticky-scroll/breadcrumbs/
  the minimap on, recomputed real work every single frame instead of only
  when the buffer actually changed** (found by a codebase self-audit,
  T510–T512): the diff gutter re-ran a full Myers diff against HEAD on
  every redraw, the sticky-scroll header and breadcrumb bar re-scanned the
  whole buffer for declarations (and recompiled the same fixed regex to do
  it) on every frame the file was scrolled, and the minimap cloned every
  line of the buffer into a fresh `String` on every frame it was visible.
  All three are now cached and skip the recompute when nothing relevant
  changed since the last frame. Most noticeable on a large file.
- **A handful of UI labels (the Theme Editor's title and all 15 color-slot
  names, Structural Replace's two menu entries) could render as their raw
  internal i18n key instead of translated text** (found scripting the
  T406 demo GIFs): a real LLVM fat-LTO codegen bug in `vix-i18n`'s
  translation-table initializer (one function doing ~2500 sequential
  `HashMap` inserts per locale — exactly the shape most likely to trip
  it), triggered only by `[profile.release]`'s `lto = true`, never by
  `cargo test` or a debug build. Switched to `lto = "thin"` (a lighter
  LTO mode, and what `[profile.dist]` — the profile actual releases
  build with — already used, so shipped releases were very likely never
  affected). See `Cargo.toml`'s own comment on `[profile.release]` and
  `tasks.md`'s T406 entry for the full investigation.
- **Switching keymaps (Vix → View → Keymap) could leave a pending Emacs
  chord armed** (found during improvement plan T149's `App` bool-to-enum
  pass): resetting per-keymap state on a keymap switch only ever cleared
  a pending `Ctrl+X` prefix, so a pending `C-c …` or `C-c p …` chord
  survived the switch and could fire unexpectedly on the very next key
  in the new keymap. Consolidating the six separate chord-prefix flags
  into one `EmacsChord` enum made the reset a single, unconditional
  assignment, closing the gap as a direct consequence.
- **Three real LSP bugs found by the T123 audit** (above): the
  `initialize` request's advertised `capabilities` didn't match reality —
  it claimed `"didSave": false` while `textDocument/didSave` is actually
  sent, and declared no support for most already-implemented features
  (rename, code actions, document/workspace symbols, signature help,
  references, code lens, inlay hints, folding/selection ranges, document
  highlight, linked editing, call hierarchy, `workspace/applyEdit`,
  `workspace/executeCommand`) — a spec-correct server could reasonably
  withhold behavior for capabilities a client never declared. A JSON-RPC
  `error` response was silently dropped instead of being surfaced — a
  failed rename/code-action/format/… just appeared to do nothing, with no
  feedback; now shown on the status line as `LspEvent::RequestFailed`
  (`status.lsp_request_failed`). Signature help was manual-invoke-only; it
  now also auto-triggers right after typing `(`/`,` inside a call, matching
  every other editor's convention.
- **`docs/dictionaries/` and `crates/vix-spellcheck/spec/dictionaries/`
  were silently uncommitted.** `.gitignore`'s `dictionaries/` pattern
  (meant only for the ~287 MB Hunspell cache fetched separately at the
  repo root) was unanchored, so it also matched these two real, small
  documentation directories and kept them out of every commit —
  invisible locally (the untracked files still sat on disk) but breaking
  `scripts/check-docs` and CI's `lychee` link check in a fresh clone
  (`docs/SUMMARY.md`'s link to `dictionaries/index.md` had nothing to
  resolve to). Root-anchored to `/dictionaries/`; both directories are
  now tracked. Also fixes a bad relative link in the new
  `tui/examples/demo-workspace/notes.md` (T501, above) caught by the same
  `lychee` run.
- **Two bundled themes shared one name.** `tui/themes/safelight-red.json`
  declared `"name": "Phosphor Amber"` — the same name as the real
  `phosphor-amber.json` — so **View → Theme…** only ever offered one of
  the two (a red-on-black theme, unreachable under its own name). Found
  while adding regression tests for T203; renamed to `Safelight Red`.
- **`cargo build`/`cargo test` stack overflow on `App::new()`.** The
  fuller `locales/` catalog above (T148) pushed `rust_i18n`'s generated
  translation-table initializer — one very large function, unoptimized
  in a debug build — past the default 8 MiB thread stack. A targeted
  `[profile.dev.package.vix-i18n] opt-level = 2` in the root
  `Cargo.toml` fixes it (a release build was never affected).
- **Flaky `sqlite_connect_browse_query_and_filter`** (improvement plan
  T009): the recurring `ubuntu-latest`-only CI flake was the test
  harness's own wait for an async query, bounded by a fixed spin-count
  budget with no relationship to actual wall-clock time, not a race in
  `vix-db` itself. Replaced with a 30-second wall-clock deadline
  (`tui/tests/db_smoke.rs`'s `drain_query`).
- **Command palette's Files mode is now ranked** (improvement plan T153):
  results are scored with the same fuzzy ranking Commands mode uses and
  sorted accordingly, instead of showing raw filesystem-walk order (not
  portable across filesystems, and not relevance-ranked).
- **An unrecognized persisted keymap id no longer fails silently**
  (improvement plan T146): a corrupted `settings.toml` naming an unknown
  keymap is now reported in the messages panel at startup and falls back
  to Apple, instead of silently mapping to Apple with no indication
  anything was wrong.
- **File Explorer and the DB workbench's SQL statement editor could
  scroll past the end of their own list** (improvement plan T144): the
  new shared `vix-list-state` crate's `ensure_visible` clamps scroll
  against the list length for every migrated panel, and these two were
  the only ones (of 17) that had never done so — found while
  unifying 17 panels' near-identical scroll-cursor logic into one crate,
  not chased for its own sake.

### Security

- **A trusted project script could silently import and run a second,
  unreviewed script** (improvement plan T134, a post-scripting/AI
  re-audit): `Engine::new()`'s default Rhai module resolver made
  `import "some_file";` actually load and execute a real `.rhai` file
  resolved against the process's current working directory — undermining
  the T132 workspace-trust prompt, which shows the user one script file
  and asks them to trust *it*. Verified empirically (a throwaway script
  really did load and print a value from an unrelated temp file) before
  fixing it with `engine.set_module_resolver(DummyModuleResolver::new())`;
  `import` now fails unconditionally (`crates/vix-script/tests/sandbox.rs`).
  The rest of the audit (AI provider keys go through the keyring, never a
  plaintext config value; every T125 feature is genuinely explicit-invoke
  only) found nothing else to fix.
- **`rustls` updated 0.23.43 → 0.23.45**, fixing RUSTSEC-2026-0285 (a
  TLS 1.3 handshake message could be accepted across an encryption-level
  boundary it shouldn't cross; the handshake transcript stays
  authenticated either way, so this couldn't be used to alter or
  complete a handshake — see the advisory for the full detail). Pulled
  in transitively via `sqlx`/`ureq`; `cargo update -p rustls`, no code
  changes needed.
- **Persisted files that can carry sensitive content are now owner-only**
  (improvement plan T133): undo history, recorded macros, `config.toml`,
  `session.toml`, and the DB workbench's query history/saved queries are
  narrowed to 0600 on Unix. Previously these were left at the process's
  default (umask) mode, same as any other new file.

## [1.6.0] - 2026-08-29

### Added

- **A Project menu** (`vix-tasks`): six lifecycle command slots — Configure,
  Compile, Test, Install, Package, Run (`C-c p c o/c/t/i/p/r`) — resolved from
  the detected project type (Cargo, npm/yarn/pnpm/bun, Make, just,
  Python/Poetry, Go, Deno), a shareable `.vix/project.toml` override, and a
  per-user resolved-command cache, in that order. Also: **Run Task…**
  (the merged `tasks.toml` + project-type + discovered task list — discovery
  covers npm/yarn/pnpm/bun scripts, Deno tasks, Composer scripts, justfile
  recipes, go-task Taskfiles, Rake tasks, and Make targets), **Test at
  Point** (`C-c p c .`, Rust/Python/Go/JS/TS/Ruby/Elixir), **Repeat Last
  Task**, and a **Subproject ▸** family (`C-c p c m …`) that repeats the six
  lifecycle commands plus Find File, scoped to the nearest enclosing
  subproject of a monorepo. See
  [`crates/vix-tasks/spec/index.md`](crates/vix-tasks/spec/index.md).
- **Org table editor + Column View.** A structural Org table editor
  (`vix-org-table`: cell/row/column edits that keep the table aligned, plus
  pragmatic `TBLFM` formula evaluation) and an interactive, write-through
  **Column View** overlay (Org `C-c C-x C-c`) on the outline at the cursor —
  edit a headline's properties as a table, with dynamic-block (`columnview`)
  capture and update. See
  [`crates/vix-org/spec/index.md`](crates/vix-org/spec/index.md#column-view)
  and [`crates/vix-org-table/spec/index.md`](crates/vix-org-table/spec/index.md).
- **macOS: the `Command` key now drives Vix's `Control` bindings.** `Cmd+S`
  saves, `Cmd+F` finds, `Cmd+Shift+Z` redoes — the modifier is folded into
  `Control` before dispatch, so it works in every keymap with no second binding
  table. Vix asks the terminal for the kitty keyboard protocol on startup, since
  that is the only way `Command` can be reported at all; terminals without it
  (Terminal.app) are unaffected, and terminals that keep a `Cmd` shortcut for
  their own menus still never forward it.
- **Edit → Delete ▸**: delete the text unit at the cursor — **Character**
  (Emacs `C-d`), **Word**, **Sentence**, **Paragraph** (blank-line delimited),
  or **Section** (two or more blank lines delimit). Each takes the separator
  after the unit with it — or the one before it for the last unit — so the text
  closes up; Character, Word, and Sentence stay inside the line, while Paragraph
  and Section swallow the blank lines between blocks.
- **Edit → Transpose ▸** groups the transpose commands and extends them past
  characters and words: **Lines** (swap the cursor's line with the one above,
  Emacs `C-x C-t`), **Sentences**, **Paragraphs** (blank-line delimited), and
  **Sections** (two or more blank lines delimit). Each swaps the unit before
  the cursor with the unit at it, keeping the separator between them.
  Transpose Characters / Transpose Words are now **Characters** / **Words**
  inside that submenu; their actions and `Ctrl+T` / `Alt+T` keys are unchanged.
- **Edit → Wrap** (`edit.wrap`): hard-wrap (fill) the selection, or the
  paragraph at the cursor when nothing is selected, at the new `wrap_column`
  setting (default `80`). Keeps indentation, a comment/quote marker shared by
  every line, and list bullets with a hanging indent; blank lines separate
  paragraphs, and no word is ever split.

- **One Find dialog instead of four commands.** The find box now carries the two
  things that used to be separate menu items: **Replace** (`Alt+H`, or the
  button) turns a find into a find-and-replace in place, and **In:** (`Alt+I`)
  chooses where to look — **Buffer**, **Files**, or **Workspace**. Widening
  carries the query, the replacement, and the case/regex toggles to the surface
  that shows that many results, so nothing is retyped. **Find in Files…**,
  **Replace in Files…**, and **Find In Workspace…** are gone from the menu; their
  action ids (and `Ctrl+Shift+F`) still work for key bindings and the palette.
  The workspace panel takes `Alt+H` too, and `Alt+I` there moves on to the dock.
- **Edit → Find sits above Edit → Select**, and **Column Select Up** above
  **Column Select Down**, so the pair reads in arrow order.
- **Fuzz testing** (`fuzz/`, `cargo +nightly fuzz run <target>`): six
  coverage-guided targets over the code that parses input Vix did not write —
  `textops`, `org_table`, `lsp_frame` (LSP `Content-Length` framing), `vcard`,
  `conflict` (merge markers), and `http_request`. Each asserts invariants, not
  just the absence of a panic. See [`fuzz/README.md`](fuzz/README.md).
- **Benchmarks** (`tui/benches/`, `cargo bench`): Criterion benchmarks for the
  per-keystroke and per-frame paths — text transforms, opening/typing/pasting/
  undo in the editor widget, find-in-buffer, and palette fuzzy filtering.
- **`scripts/check-docs`**, now part of `scripts/check`: fails on a broken
  documentation link, a crate with no spec, a crate missing from the crate map,
  or a `README.md` that has drifted from its `index.md` twin.

### Changed

- The first-run welcome dialog is now controlled by a `show_welcome_dialog`
  setting (default `true`), replacing the inverted `welcomed` flag. Vix turns it
  off and **saves the settings immediately** after showing the dialog, instead of
  waiting for a clean exit, so a crashed or killed first run no longer brings the
  dialog back. Set it to `true` again to see the welcome screen on the next
  launch. A config file that already had `welcomed = true` shows the dialog once
  more, then settles.

### Fixed

- **Pasting in the terminal is one edit again.** `Cmd+V` (and any other paste
  made with the terminal's own shortcut) arrived as one key event per character,
  so undo removed the paste one character at a time, auto-indent re-indented
  every pasted line — an indented block walked right, closing braces included —
  and auto-pairing doubled brackets and quotes. Vix now enables **bracketed
  paste**: the text arrives in one piece and is inserted at the cursor as a
  single edit, exactly like `Ctrl+V`. Pastes into a prompt, the palette, the
  find bar, or a panel still go to that input.
- **Pasting a whole line keeps its trailing newline.** The indentation-aware
  paste dropped it, so the next paste ran onto the same line.
- **Opening a file was ~26 ms slower than it needed to be.** Every buffer
  compiled its language's Tree-sitter highlight query from scratch — on every
  file opened, every preview tab the explorer scans past with an arrow key, and
  every split, plus once per injected language. Compiled queries are now cached
  per language for the life of the process: opening a 200-line Rust file went
  from 26 ms to 0.6 ms, and a 5,000-line file from 41 ms to 15 ms.
- **Aligning a lone `|-` line no longer deletes it.** An Org table with no data
  rows has no columns to size, and rendering it produced an empty string — which
  the caller then wrote over the table's lines. It renders as `|---|` now, the
  way Emacs squares up a bare rule. (Found by the new `org_table` fuzz target.)
- **Switching the UI language showed `Language: %{locale}`.** `t!` reserves
  `locale` for choosing the target locale, so the argument never reached the
  placeholder. The placeholder is `%{language}` now.
- **A failing git command lost its reason.** The message was handed the error
  text but had nowhere to put it; there is now a `msg.git_failed_reason` string
  that shows it, in fifteen languages.
- **Command-palette filtering is ~40% faster.** The fuzzy matcher allocated a
  `Vec<char>` and a second copy of every candidate string on every keystroke;
  it now allocates once per candidate. Filtering 20,000 paths went from 4.5 ms
  to 2.8 ms per keystroke. The previous implementation is kept as a test-only
  reference that the current one must agree with, over fixed cases and a
  property test.
- **A flaky regression test made the suite unreliable.** The run-command cancel
  test judged "did the cancel get through?" with a 20-second stopwatch, and its
  own reader held the mutex *across* its poll sleep — a lock discipline
  `run_command` does not have. It was therefore measuring lock starvation (8+
  seconds under load, sometimes never) rather than the deadlock it guards. It
  now mirrors the real code and asserts how the child died — killed by a signal,
  not exited on its own — and runs in 0.2 s instead of 20-30 s.
- **The Org menu had no hover tooltips.** All 66 of its items (and submenus) now
  carry help text, so no menu item anywhere is left blank with
  `show_menu_tooltips` on.
- **The file explorer's delete confirmation showed `confirm.delete`.** The
  message had no entry in `locales/app.yml`, and a missing key renders as the
  key itself. It is translated now, and `tui/tests/i18n_keys.rs` fails the build for
  any `t!` key the catalog does not define.
- **`Ctrl+D` is forward delete in the Apple keymap.** It now removes the
  character to the right of the cursor, like the `Delete` key and every macOS
  text field, instead of falling through to the editor widget's
  add-next-occurrence caret. `Ctrl+Shift+D` still duplicates the line or
  selection, and the keymaps modeled on VS Code, IntelliJ, and Sublime keep
  their own `Ctrl+D`; in the Apple keymap, add carets with `Alt`+click or
  **Edit → Select → Select All Occurrences**.
- **Forward delete at the end of the buffer no longer backspaces.** With the
  cursor past the last character, `Delete` (and now `Ctrl+D`) stepped right —
  a no-op there — and then deleted backwards, eating the character *behind* the
  cursor. It is a no-op now.
- **Running the tests no longer overwrites your clipboard.** The test suite
  copied and cut through the real platform clipboard, so `cargo test` left
  whatever a test had cut (usually the word `doomed`, from a keymap test) on the
  macOS pasteboard — every later paste, in any app, produced it. The platform
  clipboard is now opt-in: `vix-clipboard` keeps an in-memory clipboard until
  `use_system` is called, and only the `vix` binary calls it, at startup.
- **Naming the open menu again now closes its dropdown.** A second click on the
  same top-level name re-opened the menu instead of toggling it shut; clicking a
  different name still switches menus. `Alt+<letter>` mnemonics toggle the same
  way and now work from inside an open dropdown or submenu, where they were
  previously ignored.
- **File explorer crash when a directory changes while it is being read.** The
  explorer sorted entries with a key that re-stats the filesystem during the
  sort, so a file or directory created or removed mid-sort could make the same
  entry compare two different ways and panic Rust's sort ("comparison function
  does not correctly implement a total order"). The key is now computed once per
  entry. This also fixes the intermittent panic in the app's render tests.

## [1.5.0] - 2026-08-05

### Added

- **File → Insert File…** (`file.insert_file`): insert another file's
  contents at the cursor, resolved against the workspace root.
- **File → Revert** (`file.revert`): reload the active buffer from disk,
  discarding unsaved edits as a single (undoable) step.
- **Emacs Org-menu parity.** The Org menu is reorganized into the Emacs
  org-mode menu groups, closing the gap analysis against
  `spec/emacs-menus/index.md`:
  - **Dates & Scheduling ▸** — active/inactive timestamps for today,
    Schedule Item… / Deadline… date prompts (weekday computed, planning
    line created or updated), and ±1-day date shifting under the cursor.
  - **Structure** — New Heading, Navigate Headings ▸ (parent, previous/next,
    same-level both ways), and Edit Structure ▸ grows Copy/Cut/Paste Subtree
    (system clipboard, paste relevels), Sort Children, and Refile Subtree…
    via a headline-chooser overlay.
  - **Show/Hide ▸** — fold-all/show-all plus sparse trees: Sparse TODO Tree
    and Sparse Tree Match… fold every subtree without a match.
  - **Editing ▸** — Emphasis wrapping, Insert Block templates, Footnote
    New/Jump (`C-c C-x f` semantics), and Edit Source Block: a `#+begin_src`
    body opens in a dedicated tab and the same action writes it back
    (`C-c '`).
  - **Archive ▸** — Archive Subtree to the sibling `<file>_archive` file
    (promoted to level 1, stamped `:ARCHIVE_TIME:`) and the ARCHIVE tag
    toggle.
  - **Hyperlinks ▸** — store/insert/follow links (`file:` with `::line`,
    `id:` resolved across project files, internal `*Headline` targets;
    web/mail URLs copy to the clipboard), next/previous link.
  - **Tags & Properties ▸** — Set Tags…, Set Property…, and a read-only
    Column View table.
  - **Agenda scoping** — a session restriction lock (`C-c C-x <`/`>`) and a
    persisted agenda file list (new `org_agenda_files` setting) ahead of the
    all-project-files default.
  - **Export ▸** — LaTeX (standalone article) and iCalendar (SCHEDULED /
    DEADLINE as all-day events) join Markdown and HTML.
  - **Emacs keymap chords** — the full `C-c` Org family plus a `C-c C-x`
    third-key table, with which-key popups; the Org menu displays the chords
    in its shortcut column.

### Changed

- Patch-level dependency bumps: `ratatui-image` 11.0.6, `clap` 4.6.5,
  `rust-i18n` 4.2.1, `rust-embed` 8.12.

## [1.4.1] - 2026-07-26

### Fixed

- **`evalexpr` held at 11.x (licensing).** `evalexpr` 12.0.0 relicensed from
  MIT to AGPL-3.0-only, and Vix 1.4.0 shipped with `evalexpr = "13"`. Vix is
  offered under "Apache-2.0 OR BSD-3-Clause OR MIT OR GPL-2.0-only OR
  GPL-3.0-only", so that dependency took the licensing choice away from anyone
  distributing a build. The Calculator now uses 11.3.1, the last MIT release;
  its behavior and tests are unchanged. **Anyone who built from 1.4.0 should
  upgrade.**
- **`portable-pty` 0.8 → 0.9**, which replaces the unmaintained `serial`
  crate (RUSTSEC-2017-0008) with `serial2`.
- **`anyhow`, `crossbeam-epoch`, and `spin` updated** off an unsoundness
  (RUSTSEC-2026-0190), a vulnerability (RUSTSEC-2026-0204), and a yanked
  release respectively.

### Added

- **Supply-chain gate on all three forges** (T003). `deny.toml` sets the
  policy — RUSTSEC advisories, a permissive license allow-list, wildcard bans,
  registry sources — and `cargo deny --workspace --all-features check`
  enforces it via `.github/workflows/security.yml`, the `deny` job in
  `.gitlab-ci.yml`, and `.forgejo/workflows/security.yml`, weekly as well as
  on every push and pull request. It deliberately sits outside the
  `scripts/check` gate: that one is reproducible offline from the lockfile,
  while the advisory database moves under a lockfile that has not changed.
  cargo-deny is pinned and checksummed rather than `cargo install`ed. See
  `spec/ci/index.md`.

## [1.4.0] - 2026-07-26

### Added

- **CI/CD on all three forges.** Vix is pushed to GitHub, GitLab, and Codeberg,
  and each now enforces the same gate as `scripts/check` — `cargo fmt --check`,
  build, Clippy pedantic with `-D warnings`, the test suite, and warnings-denied
  `cargo doc`. GitHub adds `.github/workflows/ci.yml` (lint job, Linux + macOS
  test matrix, MSRV check, `Swatinem/rust-cache`); GitLab adds `.gitlab-ci.yml`
  (check/test stages, plus a tag-triggered static musl build published to the
  package registry and a GitLab Release); Codeberg adds `.forgejo/workflows/`
  (single-job gate for Forgejo Actions, plus a tag-triggered release). Releases
  on GitHub continue to be produced by `dist`. New spec: `spec/ci/index.md`.

- **Org → Agenda submenu with the built-in agenda views.** The former single
  *Agenda Tracker* item is now an **Agenda** submenu offering the views from the
  Org manual's Agenda Views: **Weekly/Daily Agenda** (`org.agenda`), **Global
  TODO List** (`org.agenda.todo`), **Match Tags/Property…** (`org.agenda.match`,
  prompt-driven), **Search…** (`org.agenda.search`, prompt-driven), and **Stuck
  Projects** (`org.agenda.stuck`). Every view opens read-only and interactive —
  pressing `t` on a task cycles it in its source file and rebuilds the same view.
  New pure builders `org::todo_list` / `tags_match` / `search` / `stuck_projects`
  / `render_list`.
- **Org task workflow: Emacs chords, close-with-note, and an interactive
  agenda.**
  - The **Emacs** keymap now wires the Org `Ctrl+C` chord family: `C-c C-t`
    cycles a headline's TODO keyword, `C-c C-c` runs the context action (toggle
    the checkbox on the line, else recompute statistics), and `C-u C-c C-t`
    (universal argument) marks the headline `DONE` with a closing note. A new
    `C-c-` prefix indicator and which-key list make the chords discoverable.
  - **Mark Done with Note…** (`org.close_note`, in the Org menu and `C-u C-c
    C-t`): prompts for a note, then marks the headline `DONE`, stamps
    `CLOSED: [now]` under it, and logs the note into its `:LOGBOOK:` drawer —
    Emacs `org-log-done` behavior. New pure `org::close_headline`.
  - The **Agenda Tracker** is now interactive: it opens read-only, and pressing
    `t` on a task line cycles that task's TODO state directly in its source
    `.org` file, reloads any open buffer for it, and rebuilds the agenda in
    place. New pure `org::agenda_items` / `org::render_agenda` (structured items
    + a line→source map); the agenda now reindexes before compiling so newly
    added `.org` files are included.
- **Org drawer folding with Tab.** In an `.org` buffer, pressing **Tab** on a
  drawer header line (one that starts and ends with a colon, e.g.
  `:PROPERTIES:`) folds that drawer — hiding its body through `:END:` like code
  folding — and marks the collapsed header with a trailing `...`
  (`:PROPERTIES:...`). Tab again on the header unfolds it. Folding is view-only
  and never edits the buffer — so it works even in read-only buffers; on any
  other line Tab still indents. New pure helper `org::drawer_range` and editor
  method `toggle_manual_fold`; folded lines now render a trailing `...` in the
  editor generally.
- **File → Open… is now a comprehensive file browser** (new crate
  `vix-file-browser-panel`, built on `walkdir`): a recursive listing of the
  workspace root with live search — fuzzy text, `*.rs`-style globs, and
  `ext:rs` / `.rs` extension filters, all combinable, plus the classic
  `:line[:col]` jump suffix. Sort by name, size, date created, or date
  modified (`Ctrl S` cycles, `Ctrl R` flips), toggle hidden files (`Alt H`),
  navigate directories (Enter/→ enters, ← goes up), and fall back to the
  classic type-a-path prompt with `Ctrl O` (new action `file.open_path`).
  Fuzzy queries rank by relevance until an explicit sort is chosen.
- **Org → Capture submenu** (first in the Org menu), now a template-driven
  system in the shape of Emacs `org-capture` (new `vix-org-capture` crate; see
  `spec/org/capture/index.md`): named templates (the `org_capture_templates`
  setting) with `%^{Prompt}`-style placeholders (`%^{Label|choices}`,
  `%t`/`%T`/`%u`/`%U`, `%<strftime>`, `%a`, `%i`, `%f`/`%F`, `%c`, `%^g`/`%^G`,
  `%?`, `%%`), wrapped as a headline/item/checkbox/table-row, and filed at a
  target (`cursor`, `id:`, `file:`, `file+headline:`, `file+datetree:`). Five
  built-in templates ship by default — **Anything…** (`org.capture`),
  **Contact…** (`org.capture.contact`, moved from Org → Contacts → New
  Contact…), **Task…** (`org.capture.task`, a multiline review buffer,
  Alt+Enter = newline), **Babel…** (`org.capture.babel`, prompts for a
  language, opens a review buffer around a `#+begin_src`/`#+end_src` block),
  and **Note…** (`org.capture.note`, a plain headline with a `%U` creation
  timestamp) — plus **Choose Template…** (`org.capture.select`) for any
  custom templates added to `org_capture_templates`. Each `%^{}` field prompt
  now shows a live preview of the whole template above the input — answered
  fields substituted, the current one marked `‹Label›`, later ones `[Label]`,
  scrolled to keep the current field in view — instead of an isolated prompt
  box with no context.
- **Org → Priority Up/Down** (`org.priority.up`/`.down`): step a headline's
  `[#X]` priority cookie toward the `org_priority_highest`/`org_priority_lowest`
  settings (default numeric `'0'`..`'9'`, `'0'` = highest), clamped at the
  bound. New pure `org::priority`/`set_priority`/`priority_up`/`priority_down`.

### Changed

- **Help → Keyboard Shortcuts… now lists every active shortcut** in a
  two-column table — action name and key combo — assembled from the curated
  global rows, every menu-item accelerator, and the active keymap's chord
  tables (Spacemacs leader, Emacs `Ctrl X`). Click a column header to sort it
  ascending, click again for descending; type to filter; ↑↓/PgUp/PgDn and the
  wheel scroll.
- **File → Open Recent… is now a multi-column table**: file basename, path,
  size, created at, and modified at.
- **All three docks now show by default** — the left dock (explorer), right
  dock (messages), and bottom dock (`show_bottom_dock` default flipped to
  `true`). Also fixed a latent bug where, before the first render, a visible
  dock's unrecorded rectangle made clicks on row/column 0 start a dock
  resize.

- **Harmonize the modal keymaps.** Spacemacs Normal mode now shares the Vi
  keymap's Normal-mode handler, gaining the full vocabulary (`w`/`b`, `gg`/`G`,
  `dd`/`yy`/`p`, `u`, `/` + `n`/`N`, `%`, `I`/`A`); the two keymaps' separate
  Insert-mode flags were unified into one, and switching keymaps now also clears
  a pending Vi two-key operator.
- **Refactor:** the pure cursor-relative text helpers (increment/decrement
  number, smart toggle, transpose chars/words, TODO-tag matching) moved from
  `app` into `crate::textops` with their unit tests, and their three identical
  host wrappers collapsed into one `App::rewrite_at_cursor`. Behavior unchanged.
- **Media types use clean `text/<lang>` forms (no `x-` prefix)** for source code —
  `text/rust`, `text/python`, `text/typescript`, `text/java`, `text/cpp`,
  `text/csharp`, `text/c`, `text/ruby`, `text/go`, …, `application/sql`. `.ts` now
  maps to `text/typescript` and `.cs` to `text/csharp` (C# added).
- **Snippet directories load every `*.json` file** (not just `snippets.json`), and
  media-type snippets also load from the project at
  `config/media-types/<type>/snippets/`.
- **Macro commands moved to Edit → Macro** and namespaced consistently under
  `macro.*`: `toggle_macro` → `macro.record`, `play_macro` → `macro.play` (joining
  `macro.save` / `macro.play_saved`). Menu items relabeled Record / Play / Save… /
  Play Saved….
- **Edit → Lines → "Sort Lines" renamed to "Sort".**
- **Docs/spec/AGENTS harmonized** with the current feature set (keymaps list,
  Org/Debug menus, edit surfaces, snippets, media types, module map, Rust 1.95
  toolchain floor).
- **Keymap renamed "Vim" → "Vi"** — display label, id (`vim` → `vi`), and action
  (`view.keymap:vim` → `view.keymap:vi`). Older configs using `vim` still load.
- **Edit surfaces moved to Edit → Mode.** The Edit Table/Outline/JSON/YAML/Bytes
  items moved from the Tools menu into a new **Edit → Mode** submenu (labeled
  Table/Outline/JSON/YAML/Bytes). The action ids and command-palette entries are
  unchanged.
- **Case submenu moved to Tools → Convert.** The Edit → Case transforms
  (Upper/Lower/Title/Kebab/Snake/Camel/Pascal) now live under Tools → Convert.

### Fixed

- **Stale locale table after editing `locales/app.yml`.** `vix-i18n` embeds
  the translation table at macro-expansion time (`rust_i18n::i18n!`), which
  Cargo couldn't detect as a dependency — editing only `locales/app.yml`
  never triggered a rebuild, so several recently-added/renamed menu labels
  (`org.capture.task`/`.babel`/`.note`/`.select`, `org.priority.up`/`.down`)
  rendered as their raw i18n key instead of translated text until something
  else happened to recompile `vix-i18n`. Fixed with
  `crates/vix-i18n/build.rs` (`cargo:rerun-if-changed=../../locales/app.yml`);
  guarded against regressing by a new `vix-menu` test,
  `every_menu_label_translates`, that walks the whole menu tree.
- **Menu navigation.** In a dropdown, pressing `Right` on a submenu now opens it
  **and highlights its first item** (was: nothing highlighted). Pressing `Up` on
  the first dropdown item now moves to the **menu title** (nothing highlighted)
  instead of wrapping to the last item.

### Added

- **Database workbench** (new top-level **DB** menu, `Alt+D`, after **AI**;
  `spec/db`). A full-screen overlay that connects to **SQLite / PostgreSQL /
  MySQL** through embedded sqlx `Any` drivers — no external client tools — and
  presents a three-pane workbench: a schema tree, a syntax-highlighted SQL
  editor with autocomplete, and a filterable results grid. Passwords are held
  only in memory; saved connections persist without a password field. Includes:
  - **Saved connections & catalog browsing** — add/edit connections, expand
    schemas/tables/views, and view columns / indexes / foreign keys / triggers /
    constraints / **statistics** and the table's **`CREATE` statement**; `p`
    previews a table's rows, `/` filters the tree.
  - **Query editor** — statement-at-cursor execution (`F5`/`Ctrl+Enter`) and
    execute-all (`F9`), theme-colored syntax highlighting, autocomplete over
    keywords / tables / `table.column` / **`JOIN … ON` from the foreign-key
    graph**, beautify (`Alt+Shift+F`), `EXPLAIN`/`EXPLAIN ANALYZE` (`F6`/`F7`)
    with a full-scan insight, query **history** (`Ctrl+R`) and **saved queries**
    (`Ctrl+B`/`Ctrl+S`), and `:name` **bind parameters** that prompt before running.
  - **Results grid** — column select/sort/filter, cell/row yank, a scrollable
    cell viewer, **expanded row view** (`x`), **foreign-key follow** (`f`), an
    ASCII **result chart** (`c`), and **export** to CSV/TSV/JSON/NDJSON/Markdown/
    SQL. Editable table previews support **staged cell edits** (`i` to stage,
    `W` to commit as `UPDATE`s in one transaction, with conflict detection).
  - **Read-only by default** — connections open read-only (two-layer: a
    database session pragma plus a client-side write guard); `F8` toggles write
    mode, and the editor title badges the current access.
  - **Async execution** — statements and `EXPLAIN` run off the event loop with a
    live elapsed indicator and `Ctrl+C` cancellation; large results **stream** in
    batches (capped, with a truncation note).
  - **Transactions** — a client-side `TX` badge; the write-confirmation gate is
    relaxed inside an explicit transaction; **DB → Begin / Commit / Rollback**.
  - **AI SQL assistant** — `Ctrl+A` turns a natural-language question into SQL
    from the **schema only** (never row data), validated with `EXPLAIN`;
    `Ctrl+O` optimizes a query from its plan, `Ctrl+F` fixes the last error,
    `Ctrl+K` explains a query, and a leading `?` answers a schema question. Uses
    the configurable `ai_command` CLI, so it is provider-agnostic.
  - **Query log** (`Ctrl+L`) with per-statement duration/rows/origin, a Mermaid
    **ER diagram** (`Ctrl+E`), and **CSV/TSV import** (`Ctrl+U`) into a new table.
  - **Connectivity** — an optional **SSH tunnel** (`ssh -N -L`, lifetime tied to
    the connection) and a **credential waterfall** that resolves a password from
    a `password_command` or the OS keyring (macOS `security`, Linux
    `secret-tool`) before prompting, with an opt-in save-to-keyring.
- **Sublime Text keymap** (View → Keymap → Sublime Text). `Ctrl+P` Goto
  Anything, `Ctrl+Shift+P` Command Palette, `Ctrl+R` Goto Symbol, `Ctrl+G` Goto
  Line, `Ctrl+D` select occurrences, `Ctrl+L` select line, `Ctrl+J` join,
  `Ctrl+M` matching bracket, `Ctrl+Shift+D`/`Ctrl+Shift+K` duplicate/delete
  line, `Ctrl+H` replace, `Ctrl+B` build, ``Ctrl+` `` console. Plus a
  `docs/for-sublime-users/` migration guide.
- **Migration guides** for Vim, Emacs, VS Code, IntelliJ, Eclipse, Sublime
  Text, and Spacemacs users (`docs/for-*-users/`): an honest pros/cons pitch, a
  muscle-memory mapping table for each keymap, and a try-it-for-an-afternoon
  experiment.
- **Keymap improvements.** Vi: `w`/`b` words, `^`, `gg`/`G`, `dd`/`yy`/`p`, `u`,
  `/` + `n`/`N`, `%`, `I`/`A`, and `:N` / `:e [path]` commands. Emacs: `M-x`
  palette, word/page/buffer-end Meta motions, kill ring (`C-w`/`M-w`/`C-y`/`C-k`),
  transpose, `C-/` undo, and `C-x` window/buffer chords (`2`/`3`/`1`/`0`/`o`/`b`).
  VS Code: `Ctrl+\` split, `Ctrl+J` panel, ``Ctrl+` `` terminal, `Ctrl+Shift+K`
  delete line, `Ctrl+Shift+L` select all occurrences, `Ctrl+Shift+M` Problems.
- **CSpell config** (`cspell.json`) with an external custom dictionary
  (`project-words.txt`) of project/domain terms, so `cspell` can spell-check the
  repo's docs and text with the project vocabulary pre-seeded.
- **Word-level diff** in the Compare With File overlay. Changed lines now
  highlight the specific words that differ (bold/reversed) instead of coloring the
  whole line, via `similar`'s inline diff.
- **Matching tag** (Go → Matching Tag). Jump between an HTML/XML tag and its
  partner (open ↔ close), handling nested same-name tags. Pure logic in
  `crate::tags`.
- **Comment banner** (Edit → Comment Banner). Turns the current line into a boxed
  section header — the title bordered above and below by a `=` rule, each line
  prefixed with the language's line comment.
- **Go to Percent / Byte** (Go menu). Jump to a percentage through the file (by
  line) or to a byte offset, complementing Go to Line.
- **Read-only buffer toggle** (View → Read-Only). Locks the active buffer against
  edits — typing, deletes, and editing commands are blocked (with a status note),
  while navigation, selection, copy, and search still work.
- **Relative line numbers** (View → Relative Line Numbers, off by default). The
  gutter shows each line's distance from the cursor line (hybrid: the cursor line
  shows its absolute number), making count-based motions easy.
- **Line-ending conversion** (Edit → Lines → Line Endings → To LF / To CRLF),
  **Squeeze Blank Lines** (Edit → Lines), and **ROT13** (Tools → Convert). Pure
  transforms in `crate::textops`, applied to the selection or whole buffer.
- **Which-key popup.** While a chorded prefix is pending — Emacs `Ctrl+X` or the
  Spacemacs `Space` leader — a popup lists the candidate next keys and the action
  each runs, making the keymaps discoverable.
- **Clipboard history / kill-ring** (Edit → Paste from History…). Every copy/cut is
  recorded into a ring (most-recent first, de-duplicated, capped at 30); the picker
  pastes any past entry at the cursor.
- **Transpose** (Edit → Transpose Characters / Transpose Words). Swaps the two
  characters around the cursor (Emacs `C-t`; at line/buffer end swaps the last two)
  or the two neighboring words (Emacs `M-t`, preserving the separator).
- **Toggle value** (Edit → Toggle Value). Flips the token under the cursor to its
  opposite: word pairs (`true`/`false`, `yes`/`no`, `on`/`off`, `enable`/`disable`,
  `left`/`right`, `up`/`down`, `min`/`max`, `and`/`or`) whole-word with case
  preserved, and symbol pairs (`&&`/`||`, `==`/`!=`, `<=`/`>=`, `<`/`>`, `++`/`--`).
- **HTTP/REST client** (Tools → Send HTTP Request). Write a request in a
  `.http`-style buffer (`METHOD url`, `Header: value` lines, blank line, body) and
  send it with the pure-Rust `ureq` client on a background thread; the response
  (status, headers, body) opens in a new tab. Pure parser in `crate::http_client`.
- **Jump to line (labels)** (Go → Jump to Line). EasyMotion/leap-style: each
  visible line gets a short label (a, b, c, …); type it to jump the cursor there.
  Esc cancels.
- **Frecency ranking for the project switcher.** Switch Project now orders recent
  projects by frequency × recency (recent, frequently-opened projects first)
  instead of plain most-recently-used. Sessions track a visit count + last-open.
- **Offline structural selection expand.** Expand Selection now falls back to the
  Tree-sitter parse tree (smallest enclosing node, growing on repeat) when the
  file has no language server — previously it required LSP.
- **Scratch buffer** (File → New Scratch Buffer). Opens a throwaway, unsaved
  buffer with a header line for quick notes/calculations.
- **Highlight word occurrences** (View → Highlight Word Occurrences, off by
  default). Passively marks every whole-word occurrence of the identifier under the
  cursor, on its own render channel so it never clobbers (sticky) search
  highlights.
- **Align on delimiter** (Edit → Align). Pads selected lines so their first `=`,
  `:`, `,`, or `|` lands in a common column. Pure logic in `crate::align`.
- **Increment / Decrement number** (Edit menu). Bumps the integer at or after the
  cursor by one (Vim's Ctrl-A/Ctrl-X), handling a leading `-`.
- **TODO/FIXME finder** (Tools → Find TODOs…). Scans the project's files (honoring
  `.gitignore`) for comment tags — TODO, FIXME, HACK, XXX, BUG, NOTE — as whole
  words, listing them in the results panel; Enter jumps to the match.
- **Smart-case search** (find box, on by default; toggle with the Smart button or
  Alt+S). Matches case-insensitively when the query is all-lowercase, but becomes
  case-sensitive as soon as it contains an uppercase letter. The explicit Case
  toggle still forces sensitivity.
- **Surround** (Edit → Surround). Wrap the selection in a bracket/quote pair —
  parentheses, brackets, braces, angles, double/single quotes, backticks — and
  remove it by repeating the same action.
- **Minimap** (View → Minimap, off by default). A code-overview column at the
  right of the editor: each row is a band of lines drawn as a bar sized to the
  band's longest line, with the current viewport highlighted; click to jump.
  Single-pane view.
- **Call hierarchy (callers)** (Tools → Language Server → Call Hierarchy). Lists
  the incoming calls to the symbol under the cursor via LSP
  (`prepareCallHierarchy` → `incomingCalls`), shown in the references jump list.
- **Emmet expansion** (Edit → Emmet Expand). Expands the abbreviation before the
  cursor into HTML — child `>`, sibling `+`, multiply `*N`, `#id`, `.class`,
  `{text}`, and `$` numbering (e.g. `ul>li.item$*3`). Pure logic in `crate::emmet`.
- **Persistent undo.** The undo tree is saved per file on save and restored on
  reopen (under `<config>/undo/`), guarded by a content hash so it's only replayed
  when the file still matches. Setting `persistent_undo` (on by default).
- **Live Backlinks** (Org → Roam → Live Backlinks). A toggle that fills the bottom
  dock with the active node's linked + unlinked references and refreshes as you move
  between nodes.
- **Dailies calendar** (Org → Roam → Dailies → Calendar…). Opens the month grid;
  Enter on a day opens/creates that day's Org-roam daily note instead of inserting
  the date.
- **`[[` wiki-link autocomplete** for Org-roam/Node. Typing `[[` in an `.org` file
  opens node-title completion (also Org → Node → Complete Link…); accepting inserts
  the title and closes the link, without double-closing when auto-pair already
  added `]]`.
- **Rainbow brackets** (View → Rainbow Brackets, off by default). Colors `()[]{}`
  by nesting depth (6-color cycle) over the syntax colors; skipped for very large
  files. (Idea from the zee/editor feature.)
- **Sticky scroll** (View → Sticky Scroll, on by default). Pins the enclosing
  scope's header line (e.g. the `fn`/`class`/heading) at the top of the editor
  while you scroll through its body. Single-pane view. (Idea from the zee/VS Code
  feature.)
- **Indentation guides** — faint vertical bars at each indent level on the
  (non-wrapped) editor view, for space-indented buffers. (Idea from the zee/VS Code
  visual.)
- **Auto-save** (View → Auto Save, off by default). Periodically writes the active
  dirty file-backed buffer (every ~5s; plain save, no format-on-save churn).
- **Format on save** (View → Format on Save, off by default). On save it runs the
  language server's formatter and re-saves once the edits land; the plain save
  happens first, so nothing is lost if formatting is slow or unsupported.
- **Auto-reload on external change.** Files changed on disk by another process (a
  formatter, `git checkout`, a second editor) are detected (mtime poll, throttled
  to 1s): clean buffers reload automatically; a buffer with unsaved edits gets a
  one-time warning and keeps your edits.
- **Keymap renames + a new VSCode Windows keymap.** Display names dropped the `+`
  ("IntelliJ macOS"/"IntelliJ Windows") and reordered VS Code ("VSCode macOS");
  added a **VSCode Windows** keymap. Canonical ids are now full platform names
  (`vscode-macos`, `vscode-windows`, `intellij-macos`, `intellij-windows`); the
  old `vscode`/`intellij-mac`/`intellij-win` ids still load. Dropped the
  `jetbrains-*` aliases.
- **One syntax-highlight query per viewport.** The non-wrapped renderer now runs a
  single Tree-sitter highlight query over the whole visible region instead of one
  per line — cheaper while typing — and the highlight cache memoizes a single
  entry instead of one per visible line. (Idea from the zee editor.)
- **Undo tree (branch-preserving undo).** Editing after an undo no longer discards
  the redo history — it starts a new branch, so no state is ever lost. Undo/redo
  behave like a linear history by default; **Edit → Switch Undo Branch** cycles
  which branch redo follows, making every past state reachable. (Idea from the zee
  editor's edit-tree.)
- **Background (async) syntax parsing for large files.** Buffers ≥ 50 KB now
  reparse on a background thread after each edit instead of blocking the keystroke,
  with cancel-on-new-edit and generation-based stale-result rejection (the edited
  tree keeps rendering until the fresh one lands). Smaller files stay fully
  synchronous — identical behavior. (Idea from the zee editor's async parser.)
- **Org → Contacts ([org-contacts](https://github.com/doomelpa/org-contacts)).**
  Manage contacts stored as Org headlines: New Contact (skeleton with a property
  drawer), Find Contacts (name/email/phone table), Insert Field (Email/Phone/
  Address/Birthday/Nickname/Note), Birthdays, and Export to vCard 3.0. Pure logic
  in `crate::org_contacts`.
- **Help menu additions**: License (crate metadata from `Cargo.toml`), Report an
  Issue… (links the issue tracker), and Privacy Statement — each shown in a
  scrollable overlay.
- **Renamed the Debug menu to Run** (action ids `debug.*` → `run.*`) and moved it
  to just after the new Go menu (Alt+R).
- **Top-level Go menu** (promoted from Edit → Go, placed after View, Alt+N). Adds
  Go to Symbol / Declaration / Implementations / References, Next/Previous Issue
  (diagnostics) and Next/Previous Change (git hunks), and granularity submenus —
  Word, Sentence, Line, Paragraph, Section (each with Start/End/Next/Previous and
  go-to-Nth by number), plus File (Start/End). New LSP `textDocument/declaration`
  request and in-file diagnostic navigation.
- **Workspaces (multi-folder, saved to a file).** File → Open Workspace from
  File… / Save Workspace into File… / Add Folder to Workspace…. A workspace is a
  portable `.vix-workspace` (TOML) file listing project folders plus the files to
  reopen; the fuzzy finder and project index span every workspace folder.
- **base16 themes.** Ten well-known [base16](https://github.com/chriskempson/base16)
  color schemes (Tomorrow Night, Solarized Dark/Light, Gruvbox, Nord, Ocean,
  Monokai, Material, Dracula, …) generated from a compact palette table and
  merged into View → Theme. (Idea from the zee editor's base16 theme generation.)
- **`scripts/check` (and `make check`)**: a one-command local CI-parity gate —
  build + Clippy (pedantic, `-D warnings`) + full test suite. Plus Unicode/emoji
  stress fixtures in `test-data/` with a grapheme-width regression test. (Ideas
  from the zee editor.)
- **`.gitignore`-aware file finder.** The project file index now walks with the
  `ignore` crate (the engine ripgrep uses), so the fuzzy file finder honors
  `.gitignore`, `.ignore`, and git's global/excludes (even outside a git repo) and
  no longer surfaces build artifacts; `target`/`node_modules` are always pruned.
  (Idea from the zee editor.)
- **Sticky vertical "goal column."** Moving the caret up/down now remembers the
  column you started from, so passing through a short line no longer snaps the
  cursor inward (it returns to the original column on the next long line). Any
  horizontal move resets it. (Idea from the zee editor.)
- **Org checkbox & statistics cookies.** Parent checkboxes now reflect their
  children (all → `[X]`, none → `[ ]`, some → `[-]`), and `[/]`/`[%]` statistics
  cookies in headlines and list items are recomputed automatically after Toggle
  Checkbox / Cycle TODO (or on demand via **Org → Update Statistics**). Headline
  cookies count child checkboxes or child TODO headlines, honoring the
  `:COOKIE_DATA:` property (`checkbox`/`todo`, plus `recursive`). Pure logic in
  `org::update_statistics`.
- **Org → Node ([org-node](https://github.com/meedstrom/org-node) functionality).**
  A new submenu for fast, ID-based nodes where a node is a file *or* a subtree:
  nodeify the entry at the cursor (give it an `:ID:`), extract a subtree into its
  own file node (leaving an `[[id:…]]` link), insert a `#+transclude:` directive,
  list dead ID links, rename a file by its `#+title:`, and rebuild the node cache —
  alongside shared find / insert-link / random / backlinks. Pure helpers in
  `crate::roam`; see `spec/org/index.md`.
- **Org → Roam ([Org-roam](https://www.orgroam.com/) note-taking).** A new submenu
  for networked, Zettelkasten-style notes over a directory of `.org` files: find /
  capture / random node, insert `[[id:…]]` node links, a backlinks buffer (linked
  + unlinked references), dailies (today / capture / go-to-date), node metadata
  (tags / aliases / refs), a Mermaid node graph, and a stateless database sync that
  lists every node. Pure logic in `crate::roam`; see `spec/org/index.md`.
- **Tools → Draw (ditaa ASCII art).** A new submenu inserts ASCII-art shapes for
  [ditaa](https://ditaa.sourceforge.net/) diagrams: rectangles, rounded
  rectangles, document/storage shapes, horizontal/vertical (and dashed) lines,
  arrows (right/left/up/down), a point, a two-box flow, and a colored box. See
  `spec/tools/draw/index.md`.
- **PlantUML media type** (`text/plantuml`, `.plantuml`/`.puml`) plus a bundled
  snippet library (diagram skeleton, sequence/class/use-case/activity/state/
  component constructs, notes, skinparam) **and a 41-diagram example gallery**
  imported from `joelparkerhenderson/plantuml-examples` (activity, archimate,
  C4, class, deployment, ERD, gantt, mind-map, sequence, state, timing, …).
- **Graphviz media type** (`text/graphviz`, `.graphviz`/`.gv`/`.dot`) plus a DOT
  snippet library (directed/undirected graphs, nodes, edges, clusters, ranks,
  attribute defaults, record nodes).
- **Mermaid media type** (`text/mermaid`, `.mmd`/`.mermaid`) plus a snippet
  library covering flowcharts, sequence/class/state/ER diagrams, gantt, pie,
  mindmap, git graph, user journey, timeline, and quadrant charts.
- **Bundled example snippet libraries** under `config/media-types/<type>/snippets/examples.json`
  for ~38 media types — the originals (Python, Plain, TypeScript, Rust, Java, C++,
  C#, JavaScript, C, Ruby, JSON, YAML, SQL) plus HTML, CSS, Markdown, Go, TOML,
  Shell, PHP, Kotlin, Swift, Lua, Scala, Haskell, Elixir, Erlang, Clojure, Dart,
  R, Julia, Groovy, PowerShell, Objective-C, F#, OCaml, Perl, and XML — many
  common snippets each, modeled on TextMate/VS Code.
- **More programming-language media types** added to the table (Scala, Haskell,
  Elixir, Erlang, Clojure, Dart, R, Julia, Groovy, PowerShell, Objective-C, F#,
  OCaml), all using the clean `text/<lang>` form.
- **`Base` column in the media-type table** — each media type is classified
  `text` or `binary` (`MediaType::is_text()`); shown in the Media Types picker.
- **JSON snippet files (global / media-type / project).** Snippets can now be
  defined in JSON files (the VS Code shape: `name → {prefix, body, description}`)
  loaded from `~/.config/vix/global/snippets/snippets.json`, per-media-type
  (`…/media-types/<type>/snippets/snippets.json`), and a project file
  (`project_snippets`, default `config/snippets/snippets.json`). The Snippets
  picker (Tools → Snippets…) is now **searchable** and shows every in-scope
  snippet; typing a snippet **prefix** then **Tab** expands it. Bodies use the
  TextMate/VS Code tabstop syntax; interpolated shell code and `\u` are omitted.
  See `spec/snippets/index.md`.
- **Edit → Lines → Shuffle.** Randomly reorder the selected lines (or the whole
  buffer) with a Fisher–Yates shuffle (`edit.shuffle`).
- **Edit SQL mode.** A new **Edit → Mode → SQL** surface parses a `.sql` buffer
  into its statements (ignoring semicolons in strings/comments) and lists them by
  kind; reorder, delete, uppercase-format keywords, undo/redo, and save back.
  Backed by the unit-tested `edit_sql` module. See `spec/edit-sql/index.md`.
- **Media types.** A new **Tools → Media Types** picker lists common media types
  (MIME) with descriptions and extensions; type to filter, Enter to insert at the
  cursor. Opens pre-selected to the current file's type. Backed by the curated
  `spec/media-types/media-types.tsv` and the `media_type` module (with
  `for_extension` lookup). See `spec/media-types/index.md`.
- **Org → Clock In / Clock Out.** Clock In inserts an open `CLOCK: [now]` entry;
  Clock Out closes the most recent one with the end time and `=> H:MM` duration
  (local time via `jiff`). Feeds the Time Tracker report.
- **Org capture, agenda & time tracking.** **Org → Capture…** logs an idea/task
  as a `* TODO` headline via a quick prompt; **Agenda Tracker** compiles
  deadlines/scheduled items/TODOs from the project's `.org` files into a dated
  agenda; **Time Tracker** totals `CLOCK:` durations per headline into a report.
- **Org mode (basics).** A new top-level **Org** menu (`Alt+O`) brings headline
  structure editing (promote/demote and move subtree across siblings), fold
  cycling, TODO cycling (none → `TODO` → `DONE`), checkbox toggling, and export to
  Markdown / standalone HTML. Backed by the pure, unit-tested `org` module. See
  `spec/org/index.md`.
- **`affix` helpers** — `add` / `drop` / `toggle` a `prefix`/`suffix` pair around
  text (a conventional wrap: `add("alfa","bravo","charlie") == "bravoalfacharlie"`),
  for wrapping and unwrapping selections.
- **Tools → Insert → Org** now also hosts the inline **markers** (folded in from
  the former Markers submenu), with a new **Tag `:`** marker and a **Properties**
  (`:PROPERTIES: … :END:`) snippet.
- **Tools → Insert → Org / Markers / Begin-End** submenus — Org inserts Org-mode
  snippets (title/author, headlines, links/images, lists, table, TODO/DONE,
  planning lines, timestamps, drawer); Markers toggle inline emphasis (`*`/`/`/`_`
  /`+`/`~`/`=`) around the selection; Begin-End toggle `#+BEGIN_…/#+END_…` blocks.
- **Bracket / quote auto-pairing.** Typing `(`, `[`, `{`, `"`, `'`, `` ` ``
  inserts the matching closer (wrapping a selection when one exists), typing a
  closer steps over an auto-inserted one, and Backspace inside an empty pair
  deletes both. New `auto_pair` setting (on by default) and a **View → Editor →
  Auto-Pair Brackets** toggle.
- **Snippet tabstops.** Snippets (Tools → Snippets…) now support `$1`/`$2`/`$0`
  and `${1:placeholder}` fields: inserting one selects the first field and **Tab**
  walks the rest (Esc exits). Several bundled snippets gained fields. See
  `spec/snippets/index.md`.
- **Persistent macros.** Recorded keyboard macros can be saved by name
  (**Edit → Save Macro…**) to `macros.toml` and replayed in later sessions
  (**Edit → Play Saved Macro…**). See `spec/macros/index.md`.
- **View → Zoom** (In / Out / Reset) — best-effort terminal font zoom. A TUI
  can't portably resize the font, so Vix emits the font-resize escape for
  terminals that support one (xterm/urxvt) and tells you to use the terminal's
  own zoom otherwise.
- **Switch Project** (**File → Switch Project…**, `file.switch_project`) —
  re-root the editor at a recent workspace without relaunching: saves the current
  session, rebuilds explorer/Git/LSP, and restores the chosen project's session.
  See `spec/switch-project/index.md`.
- **IntelliJ & Eclipse keymaps** (**View → Keymap**) — three new keymaps
  mirroring IntelliJ (macOS and Windows defaults) and Eclipse (Windows). See
  `spec/keymaps/index.md`.
- **Spacemacs keymap** (**View → Keymap → Spacemacs**) — Vim-style modal editing
  plus a `Space` leader for menu-like command sequences (`SPC f f` open, `SPC g s`
  git, `SPC w /` split, `SPC q q` quit, …). See `spec/keymaps/index.md`.
- **Inline git blame** (**Git → Toggle Inline Blame**, `inline_blame` setting) —
  shows the cursor line's blame (`author, date · summary`) dimmed at the end of
  the line, following the cursor. See `spec/git-integration/index.md`.
- **Outline sidebar** (**View → Layout → Outline Sidebar**, `show_outline_dock`) —
  a persistent symbol list beside the editor that follows the cursor; click a row
  to jump. See `spec/outline-sidebar/index.md`.

- **Test runner.** **Tools → Run Tests** runs the configured `test_command`,
  parses the output (cargo libtest, pytest `-v`-style) into a pass/fail panel with
  ✓/✗/○ icons, jump-to-failure on click, and a summary notification. New
  `test_command` / `test_width` settings. See `spec/test-runner/index.md`.
- **Integrated debugger (DAP).** A new **Debug** menu drives an external debug
  adapter (configured via `debug_adapters`): breakpoints (gutter `●`), start/stop,
  continue, step over/into/out, pause, a call-stack + variables + watch panel, an
  evaluate REPL, and program output in the bottom dock. Built on a DAP client that
  reuses the LSP framing. See `spec/debugger/index.md`.

### Changed

- **Nested split panes (up to a 2x2 grid).** The editor split is now a binary
  tree: **View → Split → Vertical/Horizontal** split the *focused* pane, so
  repeated splits nest into a grid (up to four panes). Drag any divider to resize
  that split; Other Pane (`F6`) cycles focus; Unsplit collapses the focused pane.
  The layout persists in the session. See `spec/split-panes/index.md`.

## [0.4.0] - 2026-06-27

### Added

- **AI chat panel** (**AI → Chat…**, action `ai.chat`) — a persistent
  conversation surface for the configured assistant CLI. Each reply is remembered
  and fed back as context, so follow-up questions work; an editor selection seeds
  the input. `Alt+T` opens the last reply in a tab, `Alt+C` copies it. See
  `spec/vix-agent-panel/index.md` and `docs/agent-panel/index.md`.
- **AI edit review.** Annotate and Improve now open an accept/reject **diff
  review** (hunk by hunk) instead of overwriting the buffer immediately: `↑↓` move
  between hunks, `Space` toggles one, `a`/`r` accept/reject all, `Enter` applies,
  `Esc` discards. New `ai_diff_review` setting (on by default) controls it. See
  `spec/ai/index.md`.
- **Background results in the notification panel.** Run Command (and Git
  Pull/Push/Fetch) completions and AI menu outcomes now post to the right-dock
  notification feed (Info on success, Error on failure), giving a durable record
  beyond the transient status bar. See `spec/vix-notification-panel/index.md`.
- **Open buffers reload after a branch switch.** Switching branches now re-reads
  every clean open file from disk so it reflects the new branch; dirty buffers are
  left untouched and a notification reports the count.
- **Persistent spellcheck user dictionary.** Words added from the spell-suggest
  popup now persist across sessions in `user_dictionary.txt` (config directory)
  and are reloaded on launch, instead of being session-only.
- **Multi-line commit messages.** The Git commit prompt now accepts a multi-line
  message: `Alt+Enter` inserts a newline, `Enter` commits — so subject + body
  messages work.
- **Searchable keyboard-shortcut browser.** The Help → Shortcuts overlay (`F1`)
  now has a search field — type to filter shortcuts by key or description.
- **Tools → Insert → LaTeX** submenu — inserts Org/LaTeX markup snippets
  (headlines, link, bold/italic/underline, table, deadline/scheduled, timestamps,
  quote/verse/center blocks, drawer).
- **Tools → Insert → SQL** submenu — inserts ready-to-edit PostgreSQL snippets:
  Alter Role, Create Extension, Create Function, Create User, Grant Create, Grant
  Usage, and Create Table (with trigger + trigram index).
- **Diff gutter in soft-wrap mode.** The Git change bar in the line-number gutter
  now also renders when soft wrap is on (on a changed line's first visual row).
- **Richer session restore.** Reopening a workspace now also restores each file's
  **scroll position** and the **split-pane layout** (direction, ratio, focused
  side), not just open files, focus, and cursor. Older session files still load.
- **EditorConfig support.** Vix now reads `.editorconfig` files and applies their
  indent style/size and trim/final-newline rules per opened file, overriding the
  global settings. New `editorconfig` setting (on by default). See
  `spec/editorconfig/index.md`.
- **Task runner.** A workspace `tasks.toml` (or `.vix/tasks.toml`) defines named
  shell commands; **Tools → Tasks…** (action `tools.tasks`) lists and runs them
  through the async pipeline. See `spec/tasks/index.md`.
- **Compare With File.** **Tools → Compare With File…** (action `tools.diff`)
  shows a read-only unified diff between the active buffer and another file. See
  `spec/diff-view/index.md`.
- **Project-wide replace preview.** Workspace-wide replace now shows a
  preview/confirm overlay listing each affected file and its match count; nothing
  is written to disk until you confirm (`y`/`Enter`), with `n`/`Esc` to cancel.
- **Integrated terminal.** **Tools → Terminal** (action `tools.terminal`) opens a
  real interactive shell on a PTY (`portable-pty` + `vt100`) inside Vix —
  full-screen programs, colors, and the cursor all work. `Ctrl+]` closes it. See
  `spec/terminal/index.md`.

### Changed

- **AI menu is now CLI-agnostic.** The AI commands (Summarize, Explain, Define,
  Annotate, Improve) no longer hardcode `claude`; they run the new `ai_command`
  setting (default `claude -p "{prompt}"`). The template's `{prompt}` placeholder
  receives the instruction and the input text is piped on stdin (or substituted
  for `{file}`), so the menu can drive Codex, Mistral, a local `ollama` model, or
  any other assistant CLI. See `spec/ai/index.md` and the configuration docs.

## [0.2.0] - 2026-06-27

### Added

- **Edit surfaces (Tools menu)** — full-screen overlay editors for non-plain-text
  views of the active buffer: **Edit Table** (CSV/TSV spreadsheet, `edit_table`),
  **Edit Outline** (indented prose hierarchy with folding, `edit_outline`),
  **Edit JSON** / **Edit YAML** (foldable structured-value tree, `edit_value`),
  and **Edit Bytes** (hex/ASCII byte editor, `edit_bytes`).
- **Tools → Insert submenu** (renamed from "Generate") — inserts generated content
  at the cursor: UUID, ZID, **Markdown** and **HTML** snippets, **Lorem ipsum**
  (`lorem`), and **Date/Time** presets (ISO 8601, RFC 3339, Unix epoch).
- **QR Code generator** (Tools → QR Code) — encodes the selection or line into a
  scannable Unicode QR overlay (`qr_tool`, via the `qrcode` crate).
- **Git per-hunk unstage** (`git.unstage_hunk`) — completes interactive per-hunk
  staging alongside stage/revert; plus diff next/prev hunk navigation.
- **Select all occurrences** (`edit.select_all_occurrences`) — multi-cursor on
  every match of the selection — and **column / rectangular selection**
  (Alt+Shift+↑/↓, `edit.column_select_*`) with block editing.
- **Zen (focus) mode** (`view.zen`), an optional **breadcrumb bar**
  (`view.breadcrumbs`, `file ▸ symbol`), and **trim / final-newline on-save**
  toggles.
- **Release packaging** — `cargo-dist` (macOS arm64/x64, Windows, Linux MUSL) and
  a `Makefile` that tests then cross-builds the three targets.
- **Single-crate architecture (edition 2024).** Every former `vix-*` subcrate is
  now a module under `tui/src/`; the editor widget is the `editor_core` module
  (Tree-sitter highlight queries in `langs/`, gated behind `lang-*` features).
  The workspace has no members. See `agents/share/crate-map.md`.
- **`#![warn(clippy::pedantic)]` in every module**, with no blanket
  `#![allow(clippy::pedantic)]`/`#![allow(missing_docs)]` — findings fixed in
  code; only four targeted `struct_excessive_bools` allows remain.
- **Full Language Server Protocol support — all 25 methods** in
  `spec/lsp/language-server-protocol.tsv`: lifecycle + document sync,
  `publishDiagnostics` (colored underlines + diagnostics panel), `hover`,
  `completion` + `completionItem/resolve`, `definition`/`implementation`/
  `typeDefinition`, `references`, `documentHighlight`, `documentSymbol`,
  `workspace/symbol`, `signatureHelp`, `formatting`/`rangeFormatting`, `rename`,
  `codeAction`, `codeLens`, `selectionRange`, `foldingRange`, `inlayHint`,
  `linkedEditingRange`. Configured per language via `lsp_enabled`/`lsp_servers`
  (no built-in server); protocol core in `src/lsp_core/`, process IO in
  `src/lsp.rs`. See `spec/lsp`.
- **Editor features:** code folding (▾/▸ gutter), inline inlay hints, bookmarks
  (toggle/next/prev/list), keyboard macros, buffer-word autocomplete, overwrite
  mode, column ruler, multi-cursor up/down, line transforms (join/sort/sort-
  unique/reverse/dedupe/trim), and a shortcuts/key-menu overlay.
- **Tools:** MD5/CRC32 checksums, JWT decode, base conversion (dec/hex/bin/oct),
  a live regex tester, markdown preview, snippets, and a text-information panel.
- **Git:** stash / stash pop / commit amend, a merge-conflict resolver
  (keep ours/theirs/both, next conflict), and per-hunk stage/revert.
- **X11 Colors picker** (Tools → X11 Colors) — swatch + hex + name; inserts the
  hex. New `x11_color_picker` module.
- **HTML Characters picker** (Tools → HTML Characters) — glyph / entity / code
  point; clicking a cell inserts that cell's text. New `html_character_picker`
  module.
- **macOS VSCode keymap** — Quick Open (`Ctrl+P`), Command Palette
  (`Ctrl+Shift+P`), Go to Symbol, Go to Line, and the familiar VS Code chords.
- **Edit → Go submenu** — File Start/End, Line Number, and Line / Paragraph /
  Section Start & End cursor jumps.
- **Edit → Select** gains **Select Paragraph** and **Select Section**.
- **Scrollbars** on the file explorer and the character/color pickers.

### Changed

- **Renamed the Tools "Generate" submenu to "Insert"** (actions `tools.generate.*`
  → `tools.insert.*`); format/acronym menu labels route through `menu.name.*`
  locale keys.
- **`Alt+V` now opens the Vix menu** (the first menu); **View** moved to `Alt+I`.
- **Renamed "keyway" → "keymap"** throughout (setting, chooser module, menus, docs).
- **Renamed "project" → "workspace"** throughout — **Find In Workspace…**,
  **Workspace Dashboard**, workspace-wide search/replace, the `workspace_dashboard_panel`
  module, and the `workspace_search` module.
- **Renamed the picker crates** from `-palette`/`-panel` to `-picker`:
  `ascii_character_picker`, `html_character_picker`, `nerd_font_picker`,
  `x11_color_picker` (the ASCII one was `ascii_panel`).
- **Menu dropdowns open with nothing highlighted** — the user arrows, hovers, or
  types to pick an item (no auto-selected first row).
- **Removed the standalone Find & Replace menu item** — replace now lives inside
  the Find panel (`Ctrl+R` or `Tab` to the Replace field).
- **Per-crate specifications** moved into each crate's `spec/index.md`; the
  top-level `spec/` keeps the app-level specs.
- **Shortcut labels use spaces** instead of `+` (e.g. `Ctrl Shift Z` rather than
  `Ctrl+Shift+Z`) in menus and the keyboard-help overlay.
- **Recent-files count is configurable** via the `recent_files_max` setting
  (default 15), controlling how many entries **File → Open Recent…** keeps.
- **Spellcheck autodetects Hunspell dictionaries** from the platform's standard
  locations (`/usr/share/hunspell`, `/Library/Spelling`,
  `/opt/homebrew/share/hunspell`, `$XDG_DATA_HOME/hunspell`, and `hunspell -D`).
  The `dictionaries_dir` setting is replaced by `dictionary_path` (an extra
  directory to search; empty = autodetect only); both the standard
  `<name>.{aff,dic}` and wooorm `<name>/index.{aff,dic}` layouts are accepted.
- **Bottom-dock scrollback is configurable** via the `scrollback` setting
  (default 1000 lines, down from a hard-coded 5000); the oldest lines are dropped
  past the limit.
- **Redo shortcut is now `Ctrl+Shift+Z`** (was `Ctrl+Y`), matching the common
  undo/redo pairing.

### Added

- **Right-click context menu** in the editor: Cut / Copy / Paste, Select All /
  Select More / Select Less, and Find / Find Next / Find Previous.
- **File-explorer path filters**: filter the tree by **Include regex** and
  **Exclude regex** (command palette "Explorer: Include/Exclude Regex Filter").
  Files whose workspace-relative path fails the filter are hidden; directories
  stay visible. The explorer title shows `(filtered)` when active.
- **Outline panel** (`Ctrl+Shift+B`, or the palette "Outline"): a list of the
  active buffer's symbols (kind prefix + name); Enter or a click jumps to the
  symbol, and the cursor's enclosing symbol is selected on open. New internal
  `outline_panel` module.
- **Workspace Dashboard** (Tools → Workspace Dashboard): a live overlay showing the
  workspace folder name, disk usage (`du`), file count, and git commit count, each
  computed asynchronously and filled in as it completes. New internal
  `workspace_dashboard_panel` module.
- **Select More / Select Less** (Edit menu; `Ctrl+Shift+→` / `Ctrl+Shift+←`):
  grow or shrink the selection by a word. **Move Up / Move Down** (Edit menu;
  `Alt+↑` / `Alt+↓`) are now also surfaced in the menu.
- **Case transforms** (Edit → Case): convert the selection to Upper, Lower,
  Title, Kebab (`foo-bar`), Snake (`foo_bar`), Camel (`fooBar`), or Pascal
  (`FooBar`).
- **Workspace search path filters**: the workspace-wide search/replace panel gains
  **Include path** and **Exclude path** regex fields that narrow the searched
  files by their workspace-relative path (`Tab` cycles to them).
- **Git integration** via the new `git` module, shelling out to the `git`
  CLI. The status bar shows the current branch and a dirty dot; the file explorer
  shows colored M/A/?/D/R/U badges on changed files; the editor draws a colored
  diff gutter (added/modified/deleted) against HEAD. The **Git** menu offers a
  **Changes…** panel to stage/unstage files (`Space`/`s`/`u`) and commit (`c`),
  **Switch Branch…**, and **Pull / Push / Fetch** (streamed to the bottom dock).
- **Spell checking** (View → Editor → Toggle Spellcheck): underlines misspelled
  words in comments and string literals in red, using Hunspell dictionaries from
  the `dictionaries/<locale>/` directory (`dictionaries_dir` setting) via the new
  pure-Rust `spellcheck` module. The language follows the UI locale; code-like
  tokens (acronyms, camelCase identifiers) are skipped. Off by default. With the
  cursor on a misspelled word, **`Ctrl+;`** opens a suggestions popup with
  replace, add-to-dictionary, and ignore actions.
- **System Information panel** (Tools → System Information): a scrolling,
  read-only snapshot of the host — OS, CPU, memory, swap, disks, uptime, and
  environment (via the `sysinfo` crate). Enter or a click inserts the highlighted
  value into the editor; Esc closes. Lives in the new internal
  `system_information_panel` module.
- **Unsaved-changes prompt.** Closing a tab or quitting with unsaved changes now
  raises a modal asking to **(s)ave**, **(d)on't save**, or **(c)ancel**. Quit
  walks every dirty tab in turn before exiting. Vim `:q!` still force-quits
  without prompting.
- **ASCII panel** (Tools → ASCII): a scrolling overlay of the 128 ASCII codes
  showing each code's decimal, hexadecimal, and character representation. Arrow
  keys / PageUp / PageDown / Home / End move the highlight; Enter or a click
  inserts the highlighted character into the active editor; Esc closes. Lives in
  the new internal `ascii_character_picker` module.
- **View → Layout submenu.** The dock and status-bar toggles (Show/Hide Left
  Dock, Right Dock, Bottom Dock, Bottom Status) now live under a **Layout**
  submenu, alongside the existing **Editor** submenu.
- **Menu type-ahead.** With a menu open, typing a letter jumps to the next item
  whose label starts with it, cycling — e.g. in File, `S` → Save, `S` → Save As.
  Works inside an open submenu too.
- **Search in Workspace → Dock** (Edit → Find submenu, or the palette): search
  every workspace file for a term and list the hits in the bottom dock as
  `path:line:col` lines — each one click-to-jumps to the match. In the prompt,
  `Alt+C` toggles case-sensitivity and `Alt+R` toggles regex.
- **Run Command** (Tools → Run Command…, or the palette): prompt for a shell
  command, run it in the workspace root in a **background thread**, and **stream**
  its merged stdout/stderr into the bottom dock (shown automatically) line by
  line, with a `$ command` header and an `[exit N]` footer. The UI stays
  responsive; **Cancel Command** (Tools menu / palette) kills a running command.
- **Resizable bottom dock.** The bottom dock is pinned directly above the status
  bar, and its top edge is draggable to grow or shrink it (persisted in the
  `bottom_dock_height` setting), matching the draggable left/right docks.
- **Bottom-dock scrolling, focus & click-to-jump.** Click the bottom dock to
  focus it (its border brightens); then `↑`/`↓`, `PgUp`/`PgDn`, and `Home`/`End`
  scroll its buffer. The mouse wheel scrolls it any time; `Esc` returns focus to
  the editor. Clicking a line that names a `path:line[:col]` location (a build
  error, grep hit, …) opens that file there, making Run Command output
  actionable.
- **Bottom dock** (View → Show/Hide Bottom Dock, or the palette;
  `show_bottom_dock` setting, default off): a full-width scrollable line buffer at
  the bottom of the body for log messages, command/terminal output, data views,
  etc. State lives in the new `bottom_dock` module (line buffer + scroll).
- **Calendar month-nav arrows.** The calendar box's month header shows
  `◀ Month Year ▶`; the arrows are clickable (and mirror the `←`/`→` keys), and a
  bottom help line shows `◀ ▶ month   Esc close`.
- **Many more UI languages.** Added Italian, Korean, Turkish, Dutch, Vietnamese,
  Indonesian, Thai, Persian, Ukrainian, and Greek — plus **Klingon** (`tlh`) and
  **Sindarin** (`sjn`) — for 27 selectable languages. The full menu bar is
  translated into the 15 primary locales; other keys fall back to English.
- **Calendar click-to-insert.** In the calendar box, clicking one of the
  date-time lines (local date-time, UTC ISO instant, ISO week date) inserts that
  string into the editor; clicking a day in the month grid inserts that date
  formatted per the active locale. The box stays open for repeated inserts; a
  click outside closes it.
- **Nested submenus** in the menu bar. **View → Editor** groups the editor
  display toggles (line numbers, visible whitespace, scroll bar); **Edit → Find**
  groups the find-related items (Find, Find Next, Find Previous, Find Selection,
  Find & Replace). Arrow keys / clicks open and navigate submenus (Right or a
  click opens, Left or Esc backs out).
- **Show/Hide Editor Scroll Bar** (View → Editor, or the palette): toggle the
  editor's right-side scroll bar; the text reclaims the column when hidden.
  Persists in the `show_scrollbar` setting (default on).
- **Reopen Closed Tab** (`Ctrl+Shift+T`, File menu, or the palette): reopen the
  most recently closed file (remembers a stack of recently closed paths).
- **Close All Tabs** (File menu, after Close, or the palette): close every open
  buffer, leaving a single empty untitled buffer.
- **Find Next / Find Previous / Find Selection** in the Edit menu (after Find).
  Find Next (`Ctrl+G`) and Find Previous (`Ctrl+Shift+G`) repeat the last search
  — and now keep working **after the find box is closed** (the last pattern is
  remembered; `F3` / `Shift+F3` repeat it too). Find Selection jumps to the next
  occurrence of the selection (`Alt+N`).
- **Toggle Bottom Status** (View menu / palette / `view.status_bar`): show or
  hide the bottom status bar; the editor body reclaims the row when it is hidden.
  Persists in the `show_status_bar` setting (default on).
- **Editing comforts.** **Select All** (`Ctrl+A`, Edit menu, or the palette),
  **Duplicate Line** (`Ctrl+D` or the palette), **Move Line Up/Down**
  (`Alt+↑`/`Alt+↓` or the palette), and **Jump to Matching Bracket** (`Ctrl+]` or
  the palette). Auto-indent on Enter (carry the previous line's leading
  whitespace) was already present and is now covered by tests.
- **Nerd Font Palette** (Tools → Nerd Font Palette…, crate
  `nerd_font_picker`): a character picker showing a grid of curated Nerd
  Font glyphs. Browse with the arrow keys or the mouse; Enter or a click inserts
  the highlighted glyph into the active editor and leaves the palette open so
  several can be picked in a row; Esc closes it.
- **Menu separators.** Dropdowns group related items with non-selectable
  divider lines: in File (before Open, Close, Quit), Edit (before Cut, Toggle
  Comment, Find), and View (before Toggle Left Dock, Toggle Editor Line Numbers).
  Keyboard navigation, hover, and clicks skip separators.
- **Bracket matching.** When the cursor is on (or just after) a bracket
  `()[]{}`, its matching partner is highlighted. No auto-insertion of pairs.
- **Richer status bar.** The status bar now shows the language, line ending
  (LF/CRLF), encoding (UTF-8), and — when text is selected — the selected
  character and line count, alongside the existing line:column.
- **Fully-custom editor widget (`editor_core`) with soft wrap.** The editor was
  migrated from the vendored `editor_core` fork to an in-house widget:
  the Tree-sitter highlighting + buffer + undo/redo engine is reused, while the
  editor state, input, mouse, and renderer are owned by Vix. The renderer now
  supports **soft wrap** — toggle with **View → Toggle Soft Wrap** (or the
  palette); the `soft_wrap` setting persists. Long lines wrap across screen rows
  with cursor, scroll, and mouse all wrap-aware. (Also fixed a latent panic when
  jumping to a line past the end of the buffer.)

- **Internationalization** via `rust-i18n`. The entire UI is translatable; 15
  languages are selectable (English, Spanish, French, German, Welsh fully
  translated; Irish, Scottish Gaelic, Polish, Portuguese, Russian, Arabic, Hindi,
  Bengali, Chinese, Japanese with menu/theme coverage and English fallback).
  Language is chosen with `--locale`, the `locale` setting, or **View → Locale…**
  (a live chooser). English is the fallback. See `docs/i18n.md`.
- **Themes.** All themes are **JSON themes** with per-region RGB colors (menu
  bar, status bar, left/right dock, editor) and optional editor cursor and syntax
  colors. Dark and Light ship bundled; more are bundled too, and users can add
  their own in `~/.config/vix/themes/*.json`. Chosen live in **View → Theme…**.
  See `docs/themes.md`.
- **Configuration** via `confy`, stored as TOML in the platform config directory.
  New `theme` and `locale` settings. See `docs/configuration.md`.
- **Command-line interface** via `clap`: positional files (with optional
  `path:line:col`) and a `--locale` flag; `--help` / `--version`.
- **Vix menu** (first in the bar) with **About Vix** (shows `Vix <version>`),
  **Website**, and **Email** — each opens a modal dialog with an **Ok** button.
  The Website/Email dialogs show the text in a selectable text field (drag or
  arrow-select, `Ctrl+C` to copy).
- **Keymaps** (**View → Keymap…**, module `keymap_model`): choose the
  keyboard navigation style, which changes how keys are dispatched. The choice
  persists (`keymap` setting); Apple is the default.
  - **Apple** — modifier shortcuts (e.g. `Ctrl+O` open, `Ctrl+Q` quit).
  - **Emacs** — `Ctrl` chords and the `Ctrl+X` prefix: `Ctrl+X Ctrl+F` open,
    `Ctrl+X Ctrl+S` save, `Ctrl+X Ctrl+C` quit, `Ctrl+X k` close; cursor motion
    with `Ctrl+F/B/N/P/A/E/V`, `Ctrl+D` delete, `Ctrl+S` find, `Ctrl+G` cancel.
  - **Vim** — modal: a Normal mode (`h/j/k/l`, `0`, `$`, `x`, `i/a/o/O` to enter
    Insert, `Esc` back to Normal) and a `:` command line (`:w`, `:q`, `:q!`,
    `:wq`/`:x`, `:Ex`). The status bar shows the current mode.
- **View menu** with theme, locale, and keymap choosers and the drawer/line-number
  toggles.
- **Indentation settings** — `indent_style` (`"spaces"` / `"tabs"`) and
  `tab_width` control what the Tab key inserts (default: 4 spaces), overriding the
  editor widget's per-language default.
- **Live go-to-line preview** — in the palette's `:` mode the cursor now follows
  the line number as you type (scrolling it into view); `Enter` commits (recording
  the original position in the jump history) and `Esc` reverts. (Also fixes a
  latent panic when jumping to a line past the end of the buffer.)
- **Find occurrence of selection** (`Alt+N` / `Alt+P`, or the palette): jump to
  the next/previous occurrence of the current selection — or the word under the
  cursor when there is no selection — without opening the search bar.
- **Smart Home** — `Home` jumps to the first non-blank character of the line;
  pressing it again jumps to column 0 (toggling between the two).
- **On-save normalization** — two settings (`trim_trailing_whitespace`,
  `ensure_final_newline`, both default on) strip trailing spaces/tabs from each
  line and append a final newline when saving. (Making the previously
  always-on final-newline behavior configurable.)
- **Toggle Comment** (`Ctrl+/`, the Edit menu, or the palette): comment or
  uncomment the cursor line or every line in the selection, using the language's
  comment token (`//`, `#`, `--`), as a single undoable edit. The editor widget's
  comment-token map gained TOML/YAML (`#`) and SQL (`--`).
- **Go to Symbol in File** — a new command-palette mode (`@` prefix, or the
  "Go to Symbol in File" command) listing the current file's declarations
  (functions, types, classes, traits, modules, `#define`s, …) to fuzzy-filter
  and jump to. A fast, offline, language-agnostic heuristic — no language server.
- **Open Recent** (`File → Open Recent…`, `Ctrl+Shift+O`, or the palette): a
  chooser of recently opened files. The list (most-recent first, de-duplicated,
  capped at 15) persists in the `recent_files` setting.
- **Toggle Editor Visible Whitespace** (View menu / palette / `view.whitespace`):
  render dim glyphs for space (`·`), tab (`→`), carriage return (`␍`), and line
  ending (`¶`). Off by default; persists in the `show_whitespace` setting.
- **Dock toggle icons** in the menu bar (clickable explorer/messages toggles;
  bright when open, dim when closed).
- A visible **block cursor** in the editor, themeable via a custom theme's
  `cursor` color.
- Custom themes can set per-region **`font-style`** (`normal`/`italic`) and
  **`font-weight`** (`normal`/`bold`); the editor also applies a custom theme's
  syntax token colors.
- **Editor scrollbar drag**: press and drag the scrollbar thumb/track to scroll.
- **Resizable docks**: drag the explorer's right edge or the message drawer's left
  edge to resize them. The widths persist (`explorer_width` / `messages_width`).
- A collection of themes **bundled into the binary** (Darker, Darkest, Lighter,
  Lightest, Matrix, Turbo, Solarized Dark/Light, Dracula, Nord, Gruvbox Dark,
  Monokai, One Dark, Tokyo Night) that appear in **View → Theme…** with no
  installation. A same-named theme in `~/.config/vix/themes/` overrides a
  bundled one.
- New modules: `theme_model`, `locale_model`,
  `keymap_model`, `keyboard_shortcut_panel`,
  `calendar_panel`, `nerd_font_picker`, and `find_panel`
  (the find / find-and-replace box state).
- New docs: `docs/themes.md`, `docs/i18n.md`, `docs/configuration.md`,
  `index.md`, `AGENTS.md` (+ `agents/`), and this changelog.

### Changed

- **Docks and status bar extracted to modules.** The left dock (file
  explorer) moved to `left_dock`, the right dock (message drawer) to
  `right_dock`, and the status-bar segment formatting to
  `status_bar_panel`. The app re-exports them; behavior is unchanged.
- The main panes use a lighter border frame: the left and right docks keep only
  their inner (top + side-facing-the-editor) borders, the center editor keeps
  only its top border, and the bottom status bar gains a full-width top border
  that separates it from the body.
- The editor widget module was renamed `ratatui-code-editor` →
  `editor_core` and made **theme-aware** (configurable text,
  line-number, selection, and cursor styles, and a settable syntax palette).
- The calendar logic moved into `calendar_panel` and gained
  month navigation (Left/Right while the calendar is open).
- **Every theme is now a JSON theme.** The hardcoded monochrome Dark/Light
  *modes* were removed; **Dark** and **Light** are now ordinary bundled themes
  (`tui/themes/dark.json` / `tui/themes/light.json`, soft `[215,215,215]` on `[40,40,40]`
  and its inverse) loaded like any other. The chooser lists every theme
  (including Dark and Light) sorted by name, and the persisted `theme` setting is
  the theme's name.
- Settings moved from hand-rolled JSON to `confy` TOML.
- All public items are documented (`#![deny(missing_docs)]`); the module forbids
  `unsafe`.

### Fixed

- Panel border lines now use each pane's own foreground color (via
  `region_title`) instead of the global editor foreground, so borders match the
  pane under themes whose regions use different colors.
- In the find / replace box, clicking the Find or Replace field now focuses it
  (previously the box swallowed all mouse input, so the Replace field was only
  reachable with `Tab`, which the hint never mentioned). The hint now states
  `Tab / click: switch field` in replace mode.
- In the file explorer, `←` (Left) no longer expands a collapsed folder. It now
  collapses an expanded folder, or jumps to the parent folder when the selection
  is already collapsed — it never opens a folder.
- Duplicating the last line of a buffer with no trailing newline (`Ctrl+D`) now
  produces a real second line instead of concatenating the copy onto the
  original. Line-boundary detection at end-of-buffer was off by one, which also
  affected `Ctrl+K` (delete line) and triple-click line selection on the last
  line.
- Menu dropdown items keep at least one space between the label and the
  right-aligned keyboard shortcut (the widest item used to let them touch).
- Keyboard-only modal overlays (the calendar box, find, query-replace, workspace
  search, confirm, paste-conflict) now swallow mouse clicks instead of letting
  them fall through to the editor underneath.
- Menu mouseover now moves the selection: with a dropdown open, hovering a row
  highlights it and hovering another top-level name switches menus (any-motion
  mouse tracking is enabled for this; other panes ignore button-less motion).
- The theme, locale, and keymap choosers now respond to the mouse: clicking a
  row highlights (and, for theme/locale, live-previews) that entry instead of
  being ignored.
- The active editor tab keeps the theme background (marked with an underline)
  instead of reversed video, which showed a light background under a dark theme.
- Search-hit marks render monochrome (underline) instead of a hard-coded color.
- Overlays paint the theme background so they read correctly in the light theme.
- The menu dropdown no longer shows its raw i18n key as a title.
- Clicking an item in an open menu dropdown now runs it (and clicking away
  closes the menu).
- The tab bar paints the editor's theme background instead of resetting to the
  terminal default (it no longer shows white under a dark theme).
- Removed the gray app-name label from the right of the menu bar.

# Welcome Panel

The first-run welcome screen's scroll state.

Vix shows this overlay the first time it runs (and on demand from **Help →
Welcome…**). The *text* lives in the host's i18n catalog (the `welcome.body`
locale key) so it is translatable; this crate is pure state — it holds the
lines the host hands it and tracks the scroll offset. The host renders the
visible window with a scrollbar and forwards scroll keys.

## What's New (T826)

**Help → What's New…** (action `help.whats_new`) shows the release notes for
the running version in this same overlay. The notes are bundled at build
time: `tui/build.rs` reads the repository's `CHANGELOG.md` and keeps
`whats_new::excerpt(changelog, CARGO_PKG_VERSION)`, every `## ` section
from the first (`[Unreleased]`) through the one headed `## [<version>]`
(only the first section when none names the version), which the host embeds
with `include_str!`. A build without the changelog (the crates.io package of
`vix-tui` does not carry the repository root) embeds an empty text, and the
overlay shows the translated `help.whats_new.empty` note instead.

`whats_new::paragraphs` turns the excerpt into plain paragraphs: a `## [x] -
date` heading reads `x (date)` over a rule of `─` (`[Unreleased]` reads
the translated `help.whats_new.unreleased`), `### Kind` reads `Kind`, a
`- ` bullet reads `• `, an indented line joins the paragraph before it,
blank runs collapse, `**` is dropped and a Markdown link keeps its text.
The overlay starts with the translated title `help.whats_new.title`. The
notes themselves are the English changelog, as written.

**Once after a version change.** At startup, after the first-run welcome
check, the host compares the version recorded in `session.toml`
(`last_seen_version`, see `crates/vix-session/spec/index.md`) with the
running one. When they differ, or none is recorded, it opens What's New and
records the running version, so it appears once per new version. On the
first launch the welcome overlay is already open; then the version is only
recorded, so a new user sees the welcome screen and not both. A failure to
record is a warning in Messages (`msg.session_save_failed`).

The welcome overlay itself is the first-launch Quick Tour (T826 found it
already existed): its dismissal is persisted by turning the
`startup.show_welcome_dialog` setting off when it is first shown, which stays
the user-facing switch to see it again. It is not duplicated in
`session.toml`.

## Keys, and quitting from it (T932)

The host's `App::welcome_key` (`tui/src/app.rs`) owns the keys. The arrows,
`PgUp`/`PgDn`, `Space`, `Home` and `End` scroll; `Esc`, `Enter`, `F1` and a
plain `q` close the panel. A *command* key the panel has no use for closes it
and goes on to the keymap as if the panel had not been open
(`App::welcome_passes_key` in `tui/src/app/keymap.rs`): any `Ctrl` or `Alt`
chord, a function key other than `F1`, and, in the modal keymaps, the key
that opens the command line, `:` (Vi, Spacemacs, Helix), plus Spacemacs's
`SPC` leader. So each keymap's quit key quits from the first-launch welcome
and from What's New exactly as from the editor: `Ctrl+Q` in the Apple,
VS Code, Zed, Fresh and ttt keymaps, `C-x C-c` in Emacs, `:q`/`:qa` in Vi,
Spacemacs and Helix, `SPC q q` in Spacemacs, and **File → Quit** through
`Alt+F` in `IntelliJ`, Eclipse and Sublime, which bind no quit key. The usual
unsaved-changes question still comes first. Other plain keys stay with the
panel, so nothing is typed into the buffer behind it.

Before T932 the plain-`q` close arm ignored the modifiers: `Ctrl+Q` only
closed the dialog, and a second one was needed to quit. `scripts/bench-compare`
(T900) saw it as a warm-up launch that "did not quit within 10 s".

Tests: `tui/src/app/tests_t932_welcome_quit.rs` compares each quit sequence
from the panel and from the editor in all 14 keymaps
(`every_keymaps_quit_key_quits_from_the_welcome_panel`), checks `Alt+F` opens
the File menu, the unsaved-changes question, and that plain keys stay; the
end-to-end `e2e_tmux::ctrl_q_quits_from_the_first_launch_welcome` starts the
real binary in tmux with a fresh scratch config and sends one `Ctrl+Q`.

## Checked arithmetic

The crate follows the `rust-checked-arithmetic` spec and, outside tests, denies `arithmetic_side_effects`, `integer_division`, `modulo_arithmetic`, `as_conversions`, `indexing_slicing` and `string_slice` (RCA-ENF-3). Scrolling uses `checked_*` with declared fallbacks; the old `saturating_*` calls are gone.

| ID | Failure | Declared fallback | Why it is correct |
| -- | ------- | ----------------- | ----------------- |
| `WEL-F1` | A scroll subtraction goes below zero | `0` | A short text does not scroll, and moving up stops at the top. |
| `WEL-F2` | A scroll step does not fit | the last valid offset | Moving down stops at the end of the text. |

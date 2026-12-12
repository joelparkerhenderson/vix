# Accessibility

What Vix does so that people who use a screen reader, a magnifier, a
high-contrast palette, reduced motion or only a keyboard can use it. The
background, and what a terminal can and cannot do for a screen reader, is in
[`docs/accessibility`](../../docs/accessibility/index.md); this spec states
the rules the code keeps.

## 1. The terminal cursor follows the focus

Terminal screen readers (VoiceOver, Orca, NVDA in a console) and magnifiers
track the terminal's own (hardware) cursor, not the reversed cell Vix paints
as its caret. ratatui hides that cursor on every frame that does not place
it, so every frame places it at the **logical focus**, decided in this order
(`tui/src/ui/focus_cursor.rs`):

1. A surface that knows its caret places it: the editor's drawn caret
   (`Editor::drawn_caret`, soft wrap included), the end of the focused
   find / replace / workspace-search field, the integrated terminal's own
   cursor, a database field.
2. The **topmost overlay that takes the focus** replaces whatever the layers
   under it placed. When it places nothing itself, the cells it drew this
   frame are scanned: its drawn text caret (`█` or `▏`); else the first cell
   of its reversed-video selection (the one selection style every list, menu
   and chooser uses); else the top-left of its content, inside the border.
   Popups that only annotate the editor while the user keeps typing in it --
   hover, completion, jump labels, the which-key hint -- do not take the
   focus.
3. With no overlay open, the focused pane decides: the editor's caret, or the
   same scan over the focused dock (explorer, messages, bottom dock, IM,
   debugger).

`accessibility.terminal_cursor` (top-level key `terminal_cursor`) is
`"follow"` (the default), `"steady"` (follow, and ask the terminal for a
non-blinking cursor with `DECSCUSR`; the user's own shape is restored on exit,
on suspend and on a panic) or `"hidden"` (the cursor stays hidden, as before
this rule; surfaces whose content is a cursor -- the terminal, the database
fields -- still show theirs).

## 2. No information by color alone

Every state Vix shows in color also differs in shape or text:

- **Change gutters** (git, coverage, compare): `+` added, `~` modified, `_`
  deleted (vim-gitgutter's signs); coverage `▎` covered, `~` partial, `!`
  uncovered (`Editor::set_gutter_signs`).
- **Explorer git badges** are letters (`A`, `M`, `D`, …) as well as colors.
- **Diagnostics** are underlined and the cursor line's message is in the
  status line with its severity as a word.
- **Selection and focus** are reversed video, and a focused panel's title is
  full intensity (dimmed when not).

**Screen-reader mode** (`accessibility.screen_reader`, key `screen_reader`,
off by default) adds words where an indicator is an icon alone: the status
bar's unsaved mark reads "modified" and the git dot reads "changes" (both
translated). The unsaved mark is never dropped from a narrow status bar.
Every status message is also kept in the Messages dock, once: a message
already there (a warning that is also put on the status line) is not
listed again.

## 3. Contrast

The bundled **High Contrast** theme meets WCAG AAA (7:1) for every color pair
it defines: each region's text on its background, the editor text, every
syntax color and every state color on the editor and on every region
background, and the glyph under the cursor on the cursor color. Colors no
theme can set yet are outside that promise: the debugger's gutter signs (red
`●`, yellow `▶`), opt-in rainbow brackets and the scroll bar's markers. A theme's optional
`"semantic"` section (`dim`, `error`, `warning`, `info`, `hint`, `added`,
`modified`, `deleted`, `renamed`, `conflicted`) replaces Vix's built-in
state colors; its `dim` color replaces the terminal's dim attribute, whose real
color (and so contrast) each terminal picks, including for Org's dimmed
markup (link brackets and targets, `#+` keyword and comment lines). High
Contrast sets them all.
`tui/tests/integration/themes.rs` checks the ratios with
`vix_theme_model::contrast_ratio`. Dark and Light are held to AA (4.5:1).

## 4. Motion

Vix draws no animation: no spinner, no smooth scroll, no blinking text. The
one moving thing is the terminal's blinking cursor, which
`terminal_cursor = "steady"` turns off.

## 5. Keyboard reachability

Everything the mouse does has a keyboard path: menus (`F10`, `Alt`+letter),
the palette, focus moves between panes, and View → **Grow Panel** / **Shrink
Panel** (`view.grow_panel`, `view.shrink_panel`) for the dock resizing a drag
on an edge does (the focused explorer or messages dock by two columns, the
bottom dock by one row, with the drag's limits).

**One Esc closes an overlay and gives the focus back** (T925, after
IntelliJ's accessibility checklist, [`spec/lessons/intellij`](../lessons/intellij/index.md)).
Every overlay in the overlay table
([`spec/overlay-priority`](../overlay-priority/index.md)) closes on one
Esc, leaving the layers that were open under it, and the pane that had the
focus when it opened (the editor, the explorer, the bottom dock) has it
again. An overlay never moves the focus on its own way out: jump labels move
it to the editor only when a label is typed, and closing the notebook view
leaves it where it was. Checked two ways, each from the editor, the explorer
and the bottom dock:

- `tui/tests/action_sweep.rs::one_escape_closes_every_overlay_and_gives_focus_back`
  runs every action on a fresh App in the sweep's sandbox, presses Esc once
  after each one that opened an overlay, and in the full build checks that
  every overlay was covered;
- `tui/src/app/overlays/escape_tests.rs` opens by hand the overlays no
  action opens on a fresh App (a quit prompt, a paste conflict, a server's
  reply…), named in the sweep's `OPENED_BY_HAND` list.

Where one Esc deliberately does something else, the sweep's
`ESCAPE_EXCEPTIONS` lists it with the reason:

| Overlay or action | What Esc does | Why |
| ----------------- | ------------- | --- |
| Terminal | goes to the shell | full-screen programs and readline need Esc; `Ctrl+]` hides the terminal |
| Cowork shared terminal | goes to the host's shell | as the terminal; `Ctrl+]` closes the view |
| `oc.build`, `oc.pull`, `oc.run`, `oc.prune` | closes the form or question the action opened over the containers panel | the panel is the context the form belongs to; a second Esc closes it (checked) |

The database browser's history and saved-query lists go back to the
workbench on Esc when a connection is open; opened with none (straight
from the editor), Esc closes the browser.

**Hints name the active keymap's key** (T994). A message or hint that tells
someone to press a key gets that key from the keymap in use
(`vix_keybindings::key_for`, shown by `key_label`: `Alt+X` in Emacs,
`Ctrl+Shift+P` in VS Code), never from text written for one keymap, and
says nothing about a key the keymap doesn't have (the welcome's explorer
hint is left out in Emacs and Vi). `tui/tests/key_hints.rs` fails on a
catalog string that spells a modified key, except the strings it lists as
right in every keymap and the ones still to convert, a list that only
shrinks.

## 6. Messages are kept

The status line shows only its latest message and never times out. In
screen-reader mode each new status message is also kept in the Messages dock,
once, so one replaced before it was read can still be found there.

## 7. Where to change them

Every accessibility setting above can be changed from inside Vix, as well as
in `config.toml`: **View → Accessibility** (and the command palette, as
"View › Accessibility › …").

| Item | Action id | Setting |
| ---- | --------- | ------- |
| Screen Reader Mode (check item) | `view.screen_reader_toggle` | `screen_reader` on/off |
| Terminal Cursor ▸ Follow / Steady / Hidden (radio items) | `view.terminal_cursor_follow`, `view.terminal_cursor_steady`, `view.terminal_cursor_hidden` | `terminal_cursor` |
| High Contrast Theme | `view.theme_high_contrast` | `theme = "High Contrast"` |

Each takes effect at once and says so on the status line (translated):

- Screen-reader mode adds its words to the status bar on the next frame, and
  the confirmation itself is the first message kept in Messages.
- A terminal-cursor mode applies on the next frame: `hidden` hides the
  cursor, `follow` and `steady` place it at the focus. Choosing `steady`
  asks the terminal for a steady block (`DECSCUSR`) and leaving `steady`
  gives back the user's own cursor shape (`tui/src/entry.rs`).
- High Contrast Theme applies the bundled High Contrast theme through the
  same path View → Theme uses, and the status line says how to switch back
  (View → Theme).

These are menu-driven setting changes like View's other toggles: the new
value is kept in the in-memory settings and written to the user's
`config.toml` with the rest of the settings when Vix exits (never to a
project's `.vix/settings.toml`).

## Open decisions

- Whether `screen_reader` should switch to a linear rendering (no box
  borders, no Nerd Font icons) as the audit doc proposes.
- Whether the editor split divider and the tab strip's unsaved mark need
  keyboard / text equivalents too (see the docs page).

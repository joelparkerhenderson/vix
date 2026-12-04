# Tutorial 17: Custom Themes

[Tutorial 9](../09-make-vix-yours/index.md) showed how to pick a theme and
change one in the theme editor. This tutorial writes a theme by hand: the
file format, every color slot and what it paints, a theme that follows the
terminal's light or dark background, checking contrast, and getting a
theme into Vix's bundled set.

Menu items are written as a menu path and action id, as in
**View → Theme → Dark** (`view.theme:Dark`); every one is also in the command
palette (`C-p` (`tools.palette`), then `>` and part of the name).

## Where themes come from

- **Bundled themes** are built into the program from `tui/themes/*.json`:
  Dark (the default), Light, High Contrast, Solarized, Nord, Dracula and the
  rest, plus the `Base16 …` themes made from base16 palettes.
- **Your themes** are JSON files in the `themes/` directory beside your
  settings file: `~/.config/vix/themes/` on Linux and macOS. A theme of
  yours with the same name as a bundled one replaces it.

**View → Theme** lists them all, sorted by name. Moving through the list
previews each theme on the real screen; choosing one, for example
**View → Theme → Light** (`view.theme:Light`), applies it and saves its name
in the `theme` setting. An unknown name in `theme` falls back to Dark.

## Write a theme

Create `~/.config/vix/themes/ocean.json`:

```json
{
  "name": "Ocean",
  "menu-bar":   { "foreground": [200, 220, 240], "background": [10, 30, 50] },
  "status-bar": { "foreground": [200, 220, 240], "background": [10, 30, 50] },
  "left-dock":  { "foreground": [180, 200, 220], "background": [14, 36, 58] },
  "right-dock": { "foreground": [180, 200, 220], "background": [14, 36, 58] },
  "editor": {
    "foreground": [220, 230, 240],
    "background": [18, 42, 66],
    "cursor":     [255, 200, 80]
  },
  "syntax": {
    "keyword": [120, 190, 255],
    "string":  [150, 220, 150],
    "comment": [130, 150, 170],
    "number":  [255, 170, 120]
  },
  "semantic": {
    "error":    [255, 110, 110],
    "warning":  [255, 200, 80],
    "added":    [120, 220, 120],
    "modified": [120, 190, 255],
    "deleted":  [255, 110, 110]
  }
}
```

Then choose **Vix → Reload Settings** (`vix.reload_settings`), or restart
Vix: the themes directory is read at startup and on a reload. **Ocean** is
now in the **View → Theme** list; choose it. To start with it, put
`theme = "Ocean"` in `config.toml`.

Open a source file to see the syntax colors: keywords such as `fn` and
`let` in blue, strings in green, comments in gray.

### When it doesn't show up

Vix skips a theme file silently, so check these first:

- The file name ends in `.json` and the file is in the `themes/` directory
  beside `config.toml`, the file **Vix → Settings…** (`vix.settings`) opens.
- It is valid JSON. A trailing comma after the last entry is the usual
  mistake; `python3 -m json.tool ocean.json` or `jq . ocean.json` finds it.
- It has a `"name"`. That name, not the file name, is what the list shows
  and what the `theme` setting stores.

### Changing a theme you are using

Edit the file and save it, then choose the theme again from
**View → Theme**: Vix reads the file each time you pick a theme, so the
change shows at once. Keep `ocean.json` open in one split
(**View → Split → Vertical** (`view.split_vertical`)) and a source file in
the other while you tune it.

## Every slot

Colors are `[R, G, B]` arrays, each channel from 0 to 255. Every slot is
optional: one you leave out falls back to the editor's foreground or
background, so a theme with only an `editor` block is valid.

### Regions

| Key | What it paints |
| --- | --- |
| `menu-bar` | The menu bar at the top. |
| `status-bar` | The status bar at the bottom. |
| `left-dock` | The left dock: the file explorer. |
| `right-dock` | The right dock: Messages. |
| `editor` | The text area, and the default for everything else. |

Each region takes `foreground`, `background`, `font-style` (`"normal"` or
`"italic"`) and `font-weight` (`"normal"` or `"bold"`). The `editor` region
also takes `cursor`, the color of the block cursor.

### Syntax

The `syntax` block colors code: `keyword`, `string`, `comment` and
`number`. Those four are all it reads. The same colors are used by the
database workbench's SQL editor. A theme with no `syntax` block draws code
in the editor's foreground color only.

### Semantic

The `semantic` block colors states rather than places. A state you leave
out keeps Vix's built-in color.

| Key | Used for |
| --- | --- |
| `dim` | De-emphasized text: hints, line numbers, unfocused borders, Org markup. Setting it replaces the terminal's dim attribute, so you choose its contrast. |
| `error`, `warning`, `info`, `hint` | Diagnostics from language servers, by severity. |
| `added`, `modified`, `deleted` | The change gutter and explorer badges; also the coverage gutter (covered, partly covered, not covered). |
| `renamed`, `conflicted` | Explorer badges. |

The bundled `tui/themes/high-contrast.json` sets every slot, which makes it
a good file to copy from.

## A theme for light and dark terminals

Set `theme = "auto"` and Vix picks between two themes by the terminal's
background:

```toml
theme = "auto"
theme_light = "Solarized Light"
theme_dark = "Ocean"
```

At startup Vix asks the terminal for its background color and waits up to
200 ms for an answer, then falls back to the `COLORFGBG` variable, then to
`theme_dark`. It asks only once, so after changing the terminal's
appearance, restart Vix. See [Themes](../../themes/index.md).

## Contrast

Vix checks the contrast of its two default themes only: in Dark and Light
every text color is at least 4.5:1 against its background, and the cursor
at least 3:1 (WCAG 2.1 AA). Every other theme, yours included, is loaded as
it is, with no warning. To check yours, compare each `foreground` with its
region's `background`, and each `syntax` color with the editor
`background`, in any WCAG contrast checker. For the most contrast, start
from High Contrast.

**A single-color theme.** If all five regions have the same foreground and
the same background, and the theme sets no `syntax` and no `cursor`, Vix
treats it like the bundled Phosphor themes: everything on screen, including
gutters, diagnostics and the terminal pane, is drawn in that one color.

## Terminals with fewer colors

Themes are written in RGB. On a terminal that shows only 256 or 16 colors,
Vix converts each color to the nearest one the terminal has. It decides
from `COLORTERM`, `TERM` and `TERM_PROGRAM`; `vix --doctor` shows the
result. If your terminal shows RGB but Vix chose fewer colors, start Vix
with `COLORTERM=truecolor`. Test a theme you share on a 256-color terminal
too: two close colors can become the same one.

## Share a theme

- **Your other computers:** copy the file, or use **Vix → Export Settings…**
  (`vix.export_settings`), which includes the active custom theme.
- **Everyone who uses Vix:** propose it for the bundled set.

### Proposing a theme for the bundled set

1. Fork the repository and add your file as `tui/themes/<name>.json`, with
   a lowercase, hyphenated file name such as `ocean.json`. Every file in
   that directory is built into Vix and listed under **View → Theme**; there
   is nothing to register.
2. Give it a name no other theme uses. The test
   `bundled_theme_names_are_unique` in `tui/tests/integration/themes.rs`
   fails on a clash. Don't start it with `Base16`, which the generated themes
   use.
3. A port of a published color scheme (Solarized, Nord, Dracula and the
   like) must keep the scheme's documented colors and say where they come
   from, and the scheme's license must allow it.
4. Add it to the list in [Themes](../../themes/index.md#ready-made-themes)
   and a line to `CHANGELOG.md` under `[Unreleased]`.
5. Run `scripts/check` and open a pull request with a screenshot of the
   theme on a source file. [Development Setup](../../development.md) covers
   building and the gate.

## Where to go next

- [Themes](../../themes/index.md): the theme reference.
- `crates/vix-theme/spec/index.md`: the theme specification, including
  color-depth detection.
- [Tutorial 9: Make Vix Yours](../09-make-vix-yours/index.md): the theme
  editor, keymaps, snippets and settings.

**Previous:** [Tutorial 16 — Advanced Git](../16-advanced-git/index.md)  
**Next:** [Tutorial 18 — Extending Vix with a New Crate](../18-extending-vix-with-a-crate/index.md)

---

Vix™ and Vix IDE™ are trademarks.

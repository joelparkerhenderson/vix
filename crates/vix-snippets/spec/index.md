# Snippets

JSON snippet files: loading, scope resolution, merging, and the picker.
Reusable text templates inserted at the cursor, with **tabstops** for navigable
fields. Vix's snippets draw on the TextMate
(<https://macromates.com/textmate/manual/snippets>) and VS Code
(<https://code.visualstudio.com/docs/editing/userdefinedsnippets>) models, but the
snippet **files are JSON, not XML**, and two TextMate features are intentionally
**omitted**: interpolated shell code (`` `…` ``) and `\u` case-folding escapes.

There are two ways to use a snippet:

1. **Picker** — **Tools → Snippets…** (`tools.snippets`) lists every in-scope
   snippet; type to filter by name, prefix, or description; Enter inserts it.
2. **Prefix expansion** — type a snippet's **prefix** then press **Tab**; the word
   is replaced by the snippet body (and a tabstop session begins).

And one way to create one from existing text:

- **New Snippet from Selection** — **Tools → New Snippet from Selection…**
  (`tools.snippet_new_from_selection`) captures the active selection as a
  snippet body and prompts for a **prefix**, which becomes both the saved
  snippet's name and its expansion prefix. With no selection, this is a no-op
  (a status message says so). Saved snippets go to the **global** scope
  (`<config>/global/snippets/snippets.json`), created if it doesn't exist yet;
  a prefix that collides with an existing global snippet overwrites it. This
  covers the common "turn this block into a reusable snippet" case; editing an
  existing snippet's fields still means editing its JSON file directly.

## File format (JSON)

A snippet file is a JSON object whose **keys are snippet names** and whose values
describe each snippet — the VS Code shape:

```json
{
  "Function": {
    "prefix": "fn",
    "body": [
      "fn ${1:name}(${2}) -> ${3:()} {",
      "\t$0",
      "}"
    ],
    "description": "A Rust function"
  },
  "Print": {
    "prefix": ["pr", "println"],
    "body": "println!(\"${1:{}}\", ${2:value});$0"
  }
}
```

- **`prefix`** — a string, or an array of strings. Typing a prefix and pressing
  Tab expands the snippet. Optional (a snippet with no prefix is picker-only).
- **`body`** — a string, or an array of strings joined with newlines. Required.
- **`description`** — optional human description, shown in the picker.

Unknown fields (e.g. VS Code's `scope`) are ignored. A malformed file is skipped
with a warning rather than aborting; well-formed snippets in other files still
load.

## Tabstops (body syntax)

The body uses the TextMate/VS Code tabstop syntax:

- `$1`, `$2`, … — empty tabstops, visited in ascending order on Tab.
- `${1:placeholder}` — a tabstop pre-filled with `placeholder` (selected when
  reached, so typing replaces it).
- `$0` — the final cursor position (visited last).
- `${1:outer ${2:inner}}` — placeholders nest: Tab visits `$1` (selecting
  the whole `outer inner`), then the nested `$2`. Typing over `$1` removes
  the nested `$2` with it, so Tab then skips it (T613).
- `${1|one,two,three|}` — a choice, inserted as its first option.
- A number used twice (a mirror, `${1:x} = $1`) is visited once, at its
  first occurrence; the other copies are plain text.
- `\$`, `\}`, `\\` — a literal dollar sign, closing brace, backslash.
- A malformed construct (an unclosed `${1:`) is inserted as literal text.
- `$NAME`, `${NAME}`, `${NAME:default}` and the other variable forms
  resolve (see [Variables](#variables-t802)); `\$NAME` is a literal `$NAME`.
- `\t` / `\n` in JSON strings are a literal tab / newline in the body.

Interpolated shell code and `\u` escapes are **not** supported.

## Variables (T802)

Snippet files and LSP snippet completions resolve the same TextMate/VS Code
variables, in the one engine (`vix-snippet-tool`, see its
[spec](../../vix-snippet-tool/spec/index.md#variables-t802) for the grammar).
The App reads the values when the snippet is inserted, before the insertion
changes the buffer (`tui/src/app/snippet_vars.rs`):

| Variable | Value |
| -------- | ----- |
| `TM_SELECTED_TEXT` | the selection (empty for prefix and postfix expansion: the replaced word is not a selection) |
| `TM_CURRENT_LINE` | the caret's line, without its line ending |
| `TM_CURRENT_WORD` | the word under the caret, or the one it just ended |
| `TM_LINE_INDEX`, `TM_LINE_NUMBER` | the caret's line, from 0 and from 1 |
| `TM_FILENAME`, `TM_FILENAME_BASE` | the file's name, and without its last extension |
| `TM_DIRECTORY`, `TM_FILEPATH` | the file's folder and full path |
| `RELATIVE_FILEPATH` | the path relative to its workspace folder (the full path outside every folder) |
| `WORKSPACE_FOLDER`, `WORKSPACE_NAME` | the workspace folder holding the file (else the workspace root), and its name |
| `CLIPBOARD` | the clipboard text |
| `CURSOR_INDEX`, `CURSOR_NUMBER` | `0` and `1` (snippets are single-caret, T622) |
| `CURRENT_YEAR`, `CURRENT_YEAR_SHORT`, `CURRENT_MONTH`, `CURRENT_DATE`, `CURRENT_HOUR`, `CURRENT_MINUTE`, `CURRENT_SECOND` | local time, zero-padded (`2026`, `26`, `03`, `04`, `05`, …) |
| `CURRENT_MONTH_NAME`, `CURRENT_MONTH_NAME_SHORT`, `CURRENT_DAY_NAME`, `CURRENT_DAY_NAME_SHORT` | `March`, `Mar`, `Wednesday`, `Wed` |
| `CURRENT_SECONDS_UNIX`, `CURRENT_TIMEZONE_OFFSET` | Unix seconds; the UTC offset as `+01:00` |
| `RANDOM`, `RANDOM_HEX`, `UUID` | six random decimal digits, six random hex digits, a version 4 UUID; drawn afresh for each occurrence |
| `LINE_COMMENT`, `BLOCK_COMMENT_START`, `BLOCK_COMMENT_END` | the language's comment tokens (`//`, `/*`, `*/` for Rust; `#` for Python, shell, TOML, YAML, Org; `--` for Lua and SQL; `<!--` `-->` for HTML and Markdown); empty where the language has none |

An unsaved buffer has no path, so its path variables are empty (a default
stands in). **Decision:** month and day names are English, as `jiff`'s
`strftime` gives them and as VS Code inserts them in its English UI; they are
inserted text, not interface text, so they are not translated.

**Remote workspaces** (`ssh://`, containers, `wsl://`, T713): `TM_FILENAME`,
`TM_FILENAME_BASE`, `TM_DIRECTORY`, `TM_FILEPATH`, `RELATIVE_FILEPATH`,
`WORKSPACE_FOLDER` and `WORKSPACE_NAME` come from the **remote** path (the
path on the remote host, as the workspace shows it); the line, word, selection
and comment variables from the buffer; `CLIPBOARD`, the date and time set,
`CURRENT_TIMEZONE_OFFSET`, `RANDOM`, `RANDOM_HEX` and `UUID` from the local
machine running Vix. A Cowork buffer's path variables use its shared relative
path (without the `cowork:` prefix).

**Compatibility.** A `$NAME` in a snippet file used to be literal text; it now
resolves, and an unknown one becomes a placeholder named after it. Write
`\$NAME` (`"\\$NAME"` in JSON) for a literal one. The bundled example
`application/json` "JSON Schema" snippet's `"$schema"` was the one such case
in the repository and is now escaped.

## Scopes and file locations

Snippets are gathered from these sources and merged (later sources add to, and may
shadow by name, earlier ones). **Every `*.json` file** in a snippets directory is
loaded (so `snippets.json`, `examples.json`, etc. all count), sorted by filename:

| Scope | Location | Applies to |
| ----- | -------- | ---------- |
| Bundled | built into Vix | always |
| Global | `<config>/global/snippets/*.json` | always |
| Media-type (config) | `<config>/media-types/<type>/<subtype>/snippets/*.json` | buffers of that media type |
| Media-type (project) | `<project root>/config/media-types/<type>/<subtype>/snippets/*.json` | buffers of that media type, in this project |
| Project | `<project root>/<project_snippets>` (default `<config>/snippets/snippets.json`) | the open project |

`<config>` is Vix's config directory (e.g. `~/.config/vix/`). The media-type
segment is the buffer's media type (see [media-types](../../vix-media-type/spec/index.md)),
written **without an `x-` subtype prefix** — for example a Rust source file
(`text/rust`) resolves to `media-types/text/rust/snippets/`.

Examples:

- `~/.config/vix/global/snippets/snippets.json`
- `~/.config/vix/media-types/text/plain/snippets/snippets.json`
- `~/.config/vix/media-types/text/rust/snippets/snippets.json`
- `<project>/config/media-types/text/rust/snippets/examples.json`
- `<project>/config/snippets/snippets.json`

The project file is configurable with the **`project_snippets`** setting (a path
relative to the project root).

## As implemented in Vix

- `crate::snippets` loads and merges the JSON files (`parse_json`, scope/path
  resolution, `load_scoped`) into `Snippet { name, prefixes, body, description,
  scope }`, and provides the picker's filter state. `to_json`/`save_file` write
  the same shape back out (New Snippet from Selection). Pure parsing/merging
  and the round trip are unit tested.
- `crate::snippet_tool::parse_with_variables` turns a body into `Parsed {
  text, stops }` (the tabstop engine) with its variables resolved, shared by
  the picker, prefix and postfix expansion, and LSP snippet completions.
- The host (`App`) builds the in-scope library for the active buffer's media
  type, renders the searchable picker, expands a typed prefix on Tab, and drives
  the tabstop session (`insert_snippet_body`, `snippet_tab`).

## Postfix completion (T727)

`postfix::expand(before, family)` takes the text before the cursor and, when it
ends in `expr.key` for a template key of the file's `Family` (Rust, script,
Python, Go, C-like; chosen by `Family::from_extension`), returns the number of
characters to replace and a snippet body (`$EXPR` and the singularized loop
variable `$ITEM` substituted, `$` in the expression escaped). The expression
is an identifier/path with balanced `()`/`[]` groups. The host
(`expand_postfix` in `tui/src/app/ide_parity.rs`) tries it before prefix
snippets on Tab and inserts the body through the tabstop engine.

## Checked arithmetic

The crate follows the `rust-checked-arithmetic` spec and, outside tests, denies `arithmetic_side_effects`, `integer_division`, `modulo_arithmetic`, `as_conversions`, `indexing_slicing` and `string_slice` (RCA-ENF-3). The postfix expansion scans with `get`, `checked_*` and `split`-free lookups; the JSON export uses the alternate display of a JSON value (pretty, infallible) instead of an `unwrap_or_default` over a serializer. **Declared (SNIP-F1):** an expression whose length cannot be computed is length 0, so no expansion is offered.

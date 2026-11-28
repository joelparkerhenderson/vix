# Snippet Tool

A small library of reusable text snippets, plus the picker's selection state.

Vix's Tools → Snippets… picker lists each snippet by name; choosing one
inserts its body at the cursor. The set is curated and language-agnostic; the
host owns insertion.

## Tabstop parser

`parse` turns a snippet body into its literal text plus navigation-ordered
tabstops (`Stop { num, start, end }`, char offsets into the text, `$0`
last). It is the one tabstop engine behind the snippet picker, prefix and
postfix expansion, and LSP snippet completions. It follows the LSP/VS Code
snippet grammar: `$N`/`${N}`, `${N:placeholder}` with nesting (bounded
depth, so a hostile body cannot exhaust the stack), `${N|a,b|}` choices
(first option inserted), `\$`/`\}`/`\\` escapes, and a malformed construct
kept as literal text; a repeated number is navigated once, at its first
occurrence. `parse_with(body, Dialect::Lsp)` (`parse_lsp`, T613) also
resolves variables — `$NAME`, `${NAME}`, `${NAME:default}`, and
`${NAME/regex/format/}` — to their default text or to nothing; the default
`Dialect::Tabstops` leaves `$NAME` as literal text. The full user-facing
syntax is in the [snippets spec](../../vix-snippets/spec/index.md#tabstops-body-syntax).

## Variables (T802)

`parse_with_variables(body, &dyn Variables)` is the parser the App uses for
every snippet path (picker, prefix and postfix expansion, LSP snippet
completions). It accepts everything `parse` does and resolves the
TextMate/VS Code variables; `parse`, `parse_lsp` and `parse_with` keep their
earlier behavior for callers that pass no values.

- **Values come from the host.** `Variables::variable(name) -> Option<String>`
  is implemented by the host (the App, `tui/src/app/snippet_vars.rs`), so this
  crate reads no files, clocks, clipboards or randomness; `BTreeMap` and
  `HashMap<String, String>` implement it for tests, `NoVariables` has no
  values. `VARIABLES` lists the 34 standard names (`is_known_variable`).
- **Known, unknown.** A standard name the host has no value for is the empty
  string. Any other name with no value is **unknown**: it is inserted as its
  own name and made a placeholder, numbered after the body's highest tabstop
  (one number per distinct name in order of appearance, `$0` still last), as
  VS Code does. A number past `u32::MAX` drops the placeholder, keeping the
  text.
- **Forms.** `$NAME`, `${NAME}`; `${NAME:default}` (the default, which may
  hold tabstops, when the value is unset or empty, else the value with the
  default's stops dropped); `${NAME:+text}`, `${NAME:-text}`,
  `${NAME:?a:b}` (plain text with `\}`, `\:`, `\$`, `\/`, `\\` escapes;
  **decision:** a default starting with `+`, `-` or `?` is read as these
  conditional forms); `${NAME/regex/format/options}`.
- **Transforms.** The regex is the `regex` crate's syntax (linear time, a
  1 MiB compiled-size limit, so a hostile LSP body cannot stall the editor),
  with `\/` for a slash. Options: `g` (every match; otherwise the first),
  `i`, `m`, `s`; others are ignored. The format takes `$n`, `${n}`,
  `${n:/upcase}`, `/downcase`, `/capitalize`, `/pascalcase`, `/camelcase`
  (VS Code's rules: words are runs of ASCII letters and digits, the rest of
  each word is kept), `${n:+if}`, `${n:?if:else}`, `${n:-else}` and
  `${n:else}`; a missing group is empty. A transform of an unknown variable
  transforms the empty string. A bad regex, an unknown `/case` or a missing
  `/` makes the construct malformed, so it stays literal text.
- **Values are text.** A resolved value is never parsed again: a `$1` on the
  clipboard is inserted as `$1`.
- `\$NAME` stays the escape for a literal `$NAME`.

## Checked arithmetic

The crate follows the `rust-checked-arithmetic` spec and, outside tests, denies `arithmetic_side_effects`, `integer_division`, `modulo_arithmetic`, `as_conversions`, `indexing_slicing` and `string_slice` (RCA-ENF-3). The parser steps through the input with a checked `ahead` helper (an index past the end reads as the end), and the variable and transform code uses `get`, `checked_*` and `try_from` only. **Changed:** a tabstop number too large for a `u32` was capped at `u32::MAX`, naming a stop that was never written; it is now malformed, so the `$` stays literal text like any other malformed `$` construct.

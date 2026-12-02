# Fuzzing

Coverage-guided fuzzing over Vix's **pure cores** — the parsers and text
transforms that take input Vix did not write: a file a user opened, bytes a
language server sent, a half-typed table, a buffer full of conflict markers.

Unit tests check what a function does with the input we thought of. Fuzzing
checks that it does not *panic* on the input we did not — and in an editor a
panic is data loss, because the buffer dies with the process.

This is a **separate workspace** (`fuzz/Cargo.toml` declares its own
`[workspace]`), so `cargo build` and `cargo check --workspace` at the repo root
never try to build targets that need nightly and sanitizer instrumentation.

## Running

```sh
cargo install cargo-fuzz                 # once
cargo +nightly fuzz list                 # the targets below
cargo +nightly fuzz run textops          # fuzz until you stop it (Ctrl+C)
cargo +nightly fuzz run textops -- -max_total_time=60   # or for a fixed time
cargo +nightly fuzz build                # just compile every target
```

A crash writes the input to `fuzz/artifacts/<target>/` and prints the path.
Reproduce and minimize it with:

```sh
cargo +nightly fuzz run textops fuzz/artifacts/textops/crash-<hash>
cargo +nightly fuzz tmin textops fuzz/artifacts/textops/crash-<hash>
```

Then turn the minimized input into a **unit test in the crate that owns the
code** — the fuzz target found it, but the regression belongs next to the
function, where it runs on every `cargo test`.

## In CI

`.github/workflows/fuzz.yml` runs every target for two minutes each week (and on
demand, with a chosen length). A failure uploads the crashing input as the
`fuzz-<target>` artifact; reproduce it with `cargo +nightly fuzz run <target>
<file>`. A new target goes in that workflow's matrix as well as the table below.

## Targets

| Target | Fuzzes | The invariant |
| ------ | ------ | ------------- |
| `textops` | Every whole-text transform and cursor-relative rewrite in `vix-textops` | No panic on any text/cursor pair; a returned cursor is always a valid char offset into the returned text (the host feeds it straight to `set_cursor`); `to_lf` is idempotent; `rot13` is its own inverse |
| `org_table` | `vix-org-table`: `parse`/`render`/`align`/`recalc`/`from_delimited`/`parse_tblfm` and the field/row motions | No panic for any buffer text and any (possibly out-of-range) cursor; `render` → `parse` round-trips without losing rows |
| `lsp_frame` | `vix-lsp-core`'s `Content-Length` decoder, fed in arbitrary-sized chunks | A hostile or truncated header leaves the decoder buffering rather than panicking or over-allocating |
| `agent_frame` | `vix-authority`'s remote-agent frame codec (`agent::wire`): a byte stream of frames, and one payload | Hostile bytes from either side of the SSH channel are refused without a panic or an allocation beyond the input; a payload that decodes re-encodes to one that decodes to the same message |
| `vcard` | `vix-vcard-parser` (RFC 6350) and the accessors on the parsed card | Parsing third-party `.vcf` files is total; reading fields from a malformed card is total too |
| `codeowners` | `vix-git`'s `CodeOwners::parse`/`owners_of` on a `CODEOWNERS` text and a path (split at the first NUL) | Parsing and matching are total; every rule and section points at a real line; a path gets at most one match per group, each naming a rule; matching is deterministic |
| `conflict` | `vix-conflict-tool`'s marker finder and resolver | Returned offsets are ordered, in range, and on char boundaries — the resolver splices the buffer at them |
| `http_request` | `vix-http-client::parse_request` on `.http` buffers | Parsing is total; a request that parses has a method and a URL |
| `query_replace` | `vix-find-panel`: `matches`/`next_match`/`replace_all`/`replace_one`/`unescape`/`SearchBar::pattern`/`PathFilter` | No panic on any query/text/replacement-template triple, including multi-byte UTF-8; matches are ordered and in range; `replace_all`'s count agrees with `matches().len()` |
| `tabular_convert` | `vix-convert-tabular` (CSV/TSV/JSON core shared by all six CSV/TSV/JSON `Tools → Convert` crates) | Writing then reparsing is a *fixed point* — `write_csv(parse_csv(write_csv(rows))) == write_csv(rows)` (not "reparses to the exact original rows": the formula-injection guard on `=`/`+`/`-`/`@`/tab/CR-leading fields intentionally changes them, but is itself idempotent) |
| `structured_convert` | The four JSON⇄YAML/JSON⇄TOML `Tools → Convert` crates | Converting valid JSON to YAML/TOML and back reparses to an *equivalent* value (exact for strings/bools/null/structure; a tiny relative tolerance for numbers, since decimal-text float formatting isn't bit-exact — found on the first run: a 30-significant-digit float's last digit shifted) |
| `macro_tokens` | `vix-macros`: `decode_key`/`decode`, the `macros.toml` token parser | No panic on any token text (a user can hand-edit the file); a token that decodes re-encodes to a non-empty token |
| `im_message` | `vix-im`: `sanitize`/`sanitize_multiline`, `find_refs` + `resolve_in_root`, `find_mentions`, `parse_input`, `history::decode`, `Thread::from_json` + `reanchor` | Everything received from another person is handled totally; sanitized text holds no control or bidi-override character and sanitizing is idempotent; reference and mention ranges are on char boundaries |
| `sql_split` | `vix-edit-sql`: `split_statements`, `Editor::from_text`/`to_text`, `format_sql`, `kind`/`preview` | Statements are trimmed and non-empty; saving then splitting gives the same statements and saving is a fixed point (found on the first run: a statement ending in an unclosed string gained a `;` per save); formatting only changes ASCII case and is idempotent |
| `edit_value` | `vix-edit-value`: `Tree::from_text` (JSON and YAML), every row accessor, `to_text` | Parsing is total; every visible row is readable; the saved text reopens as a tree with the same rows that saves the same text (inputs with keys that render alike are only checked for not panicking; the first run found that limitation, now in the crate spec) |
| `settings_toml` | `vix-settings` from a string, never a config path: `toml::from_str::<Settings>`, `unknown_keys`, `merge_layer` over the defaults, `language_key_problems` | Loading any text is total; merged settings save and reload unchanged, and what they save holds no unknown key |
| `substitute` | `vix-find-panel::substitute`: the Ex `:s` `parse`, `plan` and `apply` | Parsing is total and never accepts an empty pattern; planned ranges are ascending, in bounds, exactly the pattern, on the cursor line for `:s` and at most one per line without `g`; `apply`'s length is exactly the planned one |
| `acp_wire` | `vix-acp`: the ACP line decoder (`wire::LineDecoder`), `wire::parse_incoming` and `display::sanitize` | Whatever an agent process writes is decoded and parsed without a panic |
| `cowork_invite` | `vix-cowork-net::Invite` (`FromStr` / `Display`) | Parsing any text is total; an invite that parses re-encodes to text that parses again |
| `fhir_parse` | `vix-fhir`: `parse_bundle`, `parse_operation_outcome`, `Profile::parse`, `parse_token_response`, `Spec::parse_command` | Server responses and profile files are parsed totally |
| `hl7_message` | `vix-hl7`: the MLLP `Deframer`, `Message::parse` + `pretty`, `Path::parse` | Bytes off the wire and message text never panic; the deframer stays within its bound |
| `irc_wire` | `vix-im-irc`: `codec::Line::parse`, `codec::Prefix::parse`, `ctcp::decode_action` | Every line an IRC server sends is parsed totally |
| `jwt_decode` | `vix-jwt-tool::decode` | Decoding any token text is total |
| `mcp_jsonrpc` | `vix-mcp-server`: `uri_path` and `serve` over arbitrary input bytes (an empty root, a no-op host) | A hostile MCP client's byte stream ends in a reply or an error, never a panic (an over-long line is refused, not buffered) |
| `modeline` | `vix-editorconfig::modeline::parse` on a file's head and tail | Emacs `-*- … -*-` and Vim `vim:` modelines in any file are parsed totally |
| `org_parse` | `vix-org`: `fold_ranges`, `subtree_range`, `drawer_range`, `promote`, `demote`, `cycle_todo` | Structural Org operations are total for any buffer and line |
| `snippets_json` | `vix-snippets`: `parse_json` and `to_json` | Parsing any snippet file is total; what `to_json` writes parses again |
| `jupyter_wire` | `vix-jupyter-core`: the Jupyter wire codec (`wire::decode`/`encode`), typed contents, `Output`, `strip_ansi` | Decoding is total; frames not signed with the key never get as far as JSON parsing; signed attacker-chosen JSON types and renders without a panic; error text and stripped text hold no control character except newline and tab |
| `notebook` | `vix-jupyter-core::notebook`: `Notebook::parse`/`to_text`, every cell edit, `plain_text`, `shown` (T804) | Reading an `.ipynb` is total; an unedited notebook saves back to exactly its own text; after any edit the saved text reads back with the same cells |

## Adding a target

1. The code must be **pure** — text (or bytes) in, value out, no filesystem, no
   network, no terminal. If it is not, extract the pure part first; that is the
   house pattern anyway (see `agents/conventions.md`, "Pure-logic modules").
2. Add the crate to `fuzz/Cargo.toml`'s `[dependencies]` and a `[[bin]]` entry.
3. Write `fuzz_targets/<name>.rs`. Assert the *invariants*, not just the absence
   of a panic — a fuzz target that only calls the function finds crashes but
   misses wrong answers.
4. Optionally commit a few tiny seed inputs as `fuzz/corpus/<name>/seed-*`.
5. Add it to `.github/workflows/fuzz.yml`'s matrix and document it in the table above.

## Notes

- `fuzz/artifacts/` is gitignored, and so is everything libFuzzer adds to
  `fuzz/corpus/<target>/`; only hand-written seed files named `seed-*` there
  are committed (a handful of tiny inputs per target, to start the fuzzer on
  the interesting shapes). A crash worth keeping becomes a unit test, not a
  corpus file.
- Fuzzing is not part of the CI gate or the MSRV promise (`cargo-fuzz` needs
  nightly). It is a tool for the person changing a parser.
- See [`spec/test/index.md`](../spec/test/index.md) for how fuzzing fits with the
  unit, integration, property, and benchmark layers.
- Improvement plan T007 also asked for a "modeline parsing" target
  (vim/emacs-style `-*- mode: … -*-` / `vim:` per-file settings comments).
  Modeline parsing lives in `crates/vix-editorconfig` (also covered by
  property tests, T831), and the `modeline` target above fuzzes it.

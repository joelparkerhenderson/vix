# Tutorial 18: Extending Vix with a New Crate

Vix is a Cargo workspace: a thin App shell in `tui/` over more than a
hundred focused `vix-*` crates in `crates/`. This tutorial adds a feature
the way the project's own changes are made: owner search, spec first, a
small crate with its tests, one menu item per action, every label in all
15 UI languages, and the documentation the checks expect.

The feature is a Morse code converter: a Morse submenu under
**Tools → Convert**, with an Encode and a Decode item that convert the
selection or the whole buffer, like **Tools → Convert → Base64 → Encode**
(`tools.convert.base64.encode`) and the other converters beside it. The code below was built
and its tests run on a real checkout; the outputs shown are theirs.

You need a clone of the repository and the toolchain it pins; see
[Development Setup](../../development.md). Read
[`AGENTS.md`](../../../AGENTS.md) and the
[spec-driven workflow](../../../agents/workflow.md) too: this tutorial
follows them, and they win where it is shorter.

## 1. Look for an owner first

Before adding a crate, a module or a responsibility, search for code that
already does the job, under two or three names:

```sh
git grep -n -i morse
git grep -n -i "dots and dashes"
```

Both find nothing. The crate map
([`agents/share/crate-map.md`](../../../agents/share/crate-map.md)) lists the
text converters in its "Text tools" row: `vix-base64-tool`, `vix-url-tool`
and others, one small crate per format. A Morse crate fits that pattern.

[`AGENTS.md`](../../../AGENTS.md) ("When to add a new crate") sets the bar a
new crate must clear: its own spec, its own tests, and a consumer other than
the App shell or a clear reuse story. A pure text converter with no terminal
code can be reused by the desktop GUIs, so it clears it. Something that is
only state the App shell drives belongs in the App shell instead. Record
what you found in the commit body, on its own line:

```text
Existing owner: none found (searched "morse", "dots and dashes")
```

## 2. Write the spec

The spec is the source of truth, so it comes first. Make the directory
`crates/vix-morse-tool/` and write its `spec/index.md`:

```markdown
# Morse

Morse code encode and decode, under Tools → Convert → Morse: Encode runs
the action tools.convert.morse.encode and Decode runs
tools.convert.morse.decode. Each converts the selection, or the whole
buffer when nothing is selected.

- Encoding writes each ASCII letter and digit as its ITU code, a space
  between letters and ` / ` between words. Any other character is an error
  and the buffer is left as it was.
- Decoding reads that form back, in capitals. A group of dots and dashes
  that is no letter or digit is an error.

Errors are `MorseError` (`NoCode`, `UnknownCode`), shown in the status line.

Implemented by crates/vix-morse-tool/src/lib.rs::encode and
crates/vix-morse-tool/src/lib.rs::decode, wired in tui/src/app.rs::run_action.
Tested by `tests::encode_then_decode_gives_the_text_back_in_capitals` and
`tests::a_character_without_a_code_is_an_error`.
```

In a real spec, put each code citation in backticks, as in
`crates/vix-base64-tool/src/lib.rs::encode`. (They are bare above only
because this page describes a crate that does not exist yet.) Two of the
checks read specs: `scripts/check-docs` fails when such a citation names a
file or symbol that does not exist, and
`tui/tests/spec_test_names.rs` fails when a test a spec names does not
exist. A requirement with no test says so on a line starting `Untested:`.

## 3. Create the crate

Then its `Cargo.toml`:

```toml
[package]
name = "vix-morse-tool"
version.workspace = true
edition.workspace = true
rust-version.workspace = true
license.workspace = true
repository.workspace = true
description = "Morse code encode and decode (Tools → Convert → Morse)."

[dependencies]

[lints]
workspace = true
```

Everything but the name and description comes from the root
`Cargo.toml`. `[lints] workspace = true` is required: it brings in
`unsafe_code = "forbid"`, `missing_docs = "deny"` and `clippy::pedantic`.
crates.io needs the `description` when the crate is published.

And `lib.rs`, in its `src/` directory:

```rust
//! Morse code for Vix's Tools → Convert → Morse menu.
//!
//! [`encode`] writes each letter and digit as dots and dashes, with a space
//! between letters and ` / ` between words. [`decode`] reads that form back,
//! in capitals.
//!
//! Spec: `spec/index.md` in this crate.

#![cfg_attr(
    not(test),
    deny(
        clippy::arithmetic_side_effects,
        clippy::integer_division,
        clippy::modulo_arithmetic,
        clippy::as_conversions,
        clippy::indexing_slicing,
        clippy::string_slice
    )
)]

/// Each letter and digit with its code (ITU-R M.1677-1).
const TABLE: &[(char, &str)] = &[
    ('A', ".-"),
    ('B', "-..."),
    ('C', "-.-."),
    ('D', "-.."),
    ('E', "."),
    ('F', "..-."),
    ('G', "--."),
    ('H', "...."),
    ('I', ".."),
    ('J', ".---"),
    ('K', "-.-"),
    ('L', ".-.."),
    ('M', "--"),
    ('N', "-."),
    ('O', "---"),
    ('P', ".--."),
    ('Q', "--.-"),
    ('R', ".-."),
    ('S', "..."),
    ('T', "-"),
    ('U', "..-"),
    ('V', "...-"),
    ('W', ".--"),
    ('X', "-..-"),
    ('Y', "-.--"),
    ('Z', "--.."),
    ('0', "-----"),
    ('1', ".----"),
    ('2', "..---"),
    ('3', "...--"),
    ('4', "....-"),
    ('5', "....."),
    ('6', "-...."),
    ('7', "--..."),
    ('8', "---.."),
    ('9', "----."),
];

/// Why text could not be converted.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum MorseError {
    /// A character with no Morse code, such as `?` or `é`.
    NoCode(char),
    /// A group of dots and dashes that is no letter or digit.
    UnknownCode(String),
}

impl std::fmt::Display for MorseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoCode(c) => write!(f, "no Morse code for {c:?}"),
            Self::UnknownCode(code) => write!(f, "unknown Morse code {code:?}"),
        }
    }
}

impl std::error::Error for MorseError {}

/// Encode `input`'s letters and digits as Morse code.
///
/// # Examples
/// ```
/// assert_eq!(vix_morse_tool::encode("SOS 2").unwrap(), "... --- ... / ..---");
/// ```
///
/// # Errors
/// [`MorseError::NoCode`] for any character but an ASCII letter, a digit or
/// whitespace.
pub fn encode(input: &str) -> Result<String, MorseError> {
    let mut words = Vec::new();
    for word in input.split_whitespace() {
        let mut codes = Vec::new();
        for c in word.chars() {
            let upper = c.to_ascii_uppercase();
            let Some((_, code)) = TABLE.iter().find(|(k, _)| *k == upper) else {
                return Err(MorseError::NoCode(c));
            };
            codes.push(*code);
        }
        words.push(codes.join(" "));
    }
    Ok(words.join(" / "))
}

/// Decode Morse code (letters split by spaces, words by `/`) to text.
///
/// # Examples
/// ```
/// assert_eq!(vix_morse_tool::decode("... --- ... / ..---").unwrap(), "SOS 2");
/// ```
///
/// # Errors
/// [`MorseError::UnknownCode`] for a group that is no letter or digit.
pub fn decode(input: &str) -> Result<String, MorseError> {
    let mut words = Vec::new();
    for word in input.split('/') {
        let mut text = String::new();
        for code in word.split_whitespace() {
            let Some((c, _)) = TABLE.iter().find(|(_, v)| *v == code) else {
                return Err(MorseError::UnknownCode(code.to_string()));
            };
            text.push(*c);
        }
        if !text.is_empty() {
            words.push(text);
        }
    }
    Ok(words.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_then_decode_gives_the_text_back_in_capitals() {
        let code = encode("Hello world 42").unwrap();
        assert_eq!(code, ".... . .-.. .-.. --- / .-- --- .-. .-.. -.. / ....- ..---");
        assert_eq!(decode(&code).unwrap(), "HELLO WORLD 42");
    }

    #[test]
    fn a_character_without_a_code_is_an_error() {
        assert_eq!(encode("a?"), Err(MorseError::NoCode('?')));
        assert_eq!(
            decode("... ......."),
            Err(MorseError::UnknownCode(".......".to_string()))
        );
    }
}
```

What the rules ask of this file:

- **Every public item has a doc comment**, or the build fails
  (`missing_docs`). The examples in them run as doc tests.
- **The error is a small `#[non_exhaustive]` enum** with its own `Display`,
  not a `String` ([`agents/conventions.md`](../../../agents/conventions.md)),
  so a later variant is not a breaking change.
- **No `unwrap` or `expect` outside tests**; `let … else` and `?` instead.
- **The `deny` block at the top** applies the
  [checked-arithmetic rules](../../../spec/rust-checked-arithmetic/index.md)
  to new code: no unchecked `+`, no `as`, no slicing by index.

Run its tests:

```sh
cargo test -p vix-morse-tool
```

```text
running 2 tests
test tests::a_character_without_a_code_is_an_error ... ok
test tests::encode_then_decode_gives_the_text_back_in_capitals ... ok
…
running 2 tests
test crates/vix-morse-tool/src/lib.rs - encode (line 85) ... ok
test crates/vix-morse-tool/src/lib.rs - decode (line 111) ... ok
```

and its lints: `cargo clippy -p vix-morse-tool --all-targets -- -D warnings`.

## 4. Add it to the workspace

The root `Cargo.toml` already takes every directory in `crates/` as a
member (`members = ["crates/*", "tui"]`). What it needs is the shared
dependency entry, beside the other tools in `[workspace.dependencies]`:

```toml
vix-morse-tool = { path = "crates/vix-morse-tool", version = "3.1.0" }
```

Use the workspace's current version, the one on the lines around it. Then
let the App shell use it, in `tui/Cargo.toml`:

```toml
vix-morse-tool = { workspace = true }
```

and give it a short name in `tui/src/lib.rs`, as every crate has:

```rust
pub use vix_morse_tool as morse_tool;
```

## 5. Add the menu items

Menus live in `crates/vix-menu/src/lib.rs`. Add a submenu next to the
Base64 one; the Encode and Decode labels are shared with the other
converters:

```rust
const TOOLS_CONVERT_MORSE: &[Item] = &[
    Item::leaf(
        "menu.item.tools.convert.encode",
        "tools.convert.morse.encode",
        "",
    ),
    Item::leaf(
        "menu.item.tools.convert.decode",
        "tools.convert.morse.decode",
        "",
    ),
];
```

and list it in `TOOLS_CONVERT`, in alphabetical order:

```rust
    Item::sub("menu.name.markdown", TOOLS_CONVERT_MARKDOWN),
    Item::sub("menu.name.morse", TOOLS_CONVERT_MORSE),
```

The three arguments of `Item::leaf` are the label's translation key, the
action id, and the key shown beside the item (none here). Every menu item
is also in the command palette, with no extra work.

### Translate the label

Vix never shows a hard-coded string: the label is a key in
`crates/vix-i18n/locales/menu.yml`, and so is the tooltip shown when the
pointer rests on the item (the label's key plus `.help`). Add both, with
all 15 UI languages:

<!-- cspell:disable -->

```yaml
menu.name.morse:
  en: "Morse"
  es: "Morse"
  fr: "Morse"
  de: "Morse"
  cy: "Morse"
  ga: "Morse"
  gd: "Morse"
  pl: "Morse"
  pt: "Morse"
  ru: "Морзе"
  ar: "مورس"
  hi: "मोर्स"
  bn: "মোর্স"
  zh: "摩尔斯"
  ja: "モールス"
```

<!-- cspell:enable -->

and `menu.name.morse.help` the same way, starting with
`en: "Open Morse code encode and decode commands."`. The tests in
`tui/tests/i18n_keys.rs` fail on a key that is missing or untranslated in
the core languages.

## 6. Dispatch the action

Every menu item, palette entry and key runs through one function,
`App::run_action` in `tui/src/app.rs`: one action id, one arm. Add two arms
next to the Base64 ones:

```rust
            "tools.convert.morse.encode" => {
                self.transform_selection_or_buffer_try(crate::morse_tool::encode);
            }
            "tools.convert.morse.decode" => {
                self.transform_selection_or_buffer_try(crate::morse_tool::decode);
            }
```

`transform_selection_or_buffer_try` does what every converter needs: it
takes the selection, or the whole buffer, runs the function, replaces the
text as one undo step, and on an error leaves the buffer alone and shows the
error in the status line. It also refuses a read-only tab.

## 7. Test it through the App

A unit test proves the conversion; an App test proves the wiring. App tests
live in `tui/tests/integration/`, one file per area, and drive the real
`App` without a terminal. Add one to `tui/tests/integration/editing.rs`:

```rust
#[test]
fn morse_encodes_and_decodes_the_buffer() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "SOS");
    app.run_action("tools.convert.morse.encode");
    assert_eq!(app.editor.active_tab().unwrap().text(), "... --- ...");
    app.run_action("tools.convert.morse.decode");
    assert_eq!(app.editor.active_tab().unwrap().text(), "SOS");
}
```

These tests compile inside the library, so run them with `--lib`:

```sh
cargo test -p vix-tui --lib morse
```

```text
test integration::editing::morse_encodes_and_decodes_the_buffer ... ok
```

Now try it for real: `cargo run`, type a few words, select them and choose
Tools → Convert → Morse → Encode.

## 8. Document it

The repository checks its own documentation, and a new crate trips several
of those checks until the docs catch up. Run the crate-graph tests to see
them:

```sh
cargo test -p vix-tui --test main docs_crate_graph
```

```text
Layer 0 says 65 crates, cargo metadata has 66
agents/share/crate-map.md does not name: ["vix-morse-tool"]
```

Your numbers depend on the crate count when you try it. Fix each one:

- **The crate map.** Add the crate to its row in
  `agents/share/crate-map.md` ("Text tools" here).
- **The crate count.** `AGENTS.md`, `CLAUDE.md`, `CONTRIBUTING.md`, the
  crate map, `docs/architecture/index.md`, `docs/development.md`,
  `index.md` and the `llms.txt` files state how many member crates there
  are. `git grep -w` with the old number finds them; the test names the
  ones it checks.
- **The architecture diagram.** `docs/architecture/index.md` groups crates
  by layer (how many workspace crates lie below them). A crate with no
  workspace dependencies is layer 0: add it to that subgraph and raise its
  count.
- **A user page.** `scripts/docs-coverage` lists every crate no page under
  `docs/` covers. Here it says `1 crate(s) with no detected docs coverage:
  vix-morse-tool`. Describe the menu in the [Convert](../../convert/index.md)
  page and link the crate's spec from it.
- **The generated references.** `cargo run --example list_commands -p vix-tui -- --write`
  rewrites `docs/reference/`, where the new action ids and the crate's layer
  appear. The gate fails if they are stale.
- **The changelog.** A line under `[Unreleased]` in `CHANGELOG.md`.

Spelling in Markdown is checked too: a new word goes in
`project-words.txt`.

## 9. Run the gate and land it

```sh
scripts/check
```

The full gate runs formatting, the build, clippy, every test, the feature
combinations, `cargo doc`, the semver check, the generated-reference diff
and `scripts/check-docs`, and ends with an `OK` line. Only the full run
counts before landing. While you work, `scripts/check --tier fast` checks
just the crates you changed.

Then commit on your own branch, signed, with the `Existing owner:` line in
the body, and follow [Landing a change](../../../agents/workflow.md#landing-a-change).
A new crate is published to crates.io with the others when a release is
made.

## Where to go next

- [Architecture](../../architecture/index.md): the layers and the rules
  `tui/tests/crate_layering.rs` enforces, such as no `crossterm` outside
  the App shell and `vix-input`.
- [Tutorial 13: Scripting with Rhai](../13-scripting-with-rhai/index.md):
  adding commands without changing Vix itself.
- [Architecture Decision Records](../../adr/index.md): why Vix is a workspace
  of focused crates ([ADR 4](../../adr/0004-crate-layout.md)).

**Previous:** [Tutorial 17 — Custom Themes](../17-custom-themes/index.md)  
**Next:** [all tutorials](../index.md)

---

Vix™ and Vix IDE™ are trademarks.

# Tidy a block of settings

A block of `key = value` lines grows by copy and paste: keys out of order,
the same line twice, the `=` signs ragged. Two menu items put it right:
sort and drop the duplicates, then line up the `=` signs.

Before:

```text
timeout = 30
name = "vix"
retries = 3
name = "vix"
```

## Steps

1. Select the block. For a whole file of settings, choose
   **Edit → Select → Select All** (`edit.select_all`).
2. Choose **Edit → Lines → Sort Unique** (`edit.sort_unique`). The lines are
   sorted and each repeated line is kept once.
3. Select the block again (**Edit → Select → Select All**, `edit.select_all`).
4. Choose **Edit → Align → On = (equals)** (`edit.align.equals`). Each `=` moves
   to the column after the longest key.

After:

```text
name    = "vix"
retries = 3
timeout = 30
```

## Variations

- **Edit → Lines → Remove Duplicate Lines** (`edit.remove_duplicate_lines`)
  drops repeats but keeps the order, when the order matters.
- The same submenu aligns on other separators:
  **Edit → Align → On : (colon)** (`edit.align.colon`) for YAML-style or
  object-literal lines, and **Edit → Align → On | (pipe)** (`edit.align.pipe`)
  for a Markdown table.
- Sort Unique compares whole lines, so two lines with the same key but
  different values both stay: that is a conflict to decide by hand.

This pattern is run step by step by `tidy_a_settings_block` in
`tui/tests/integration/patterns.rs`, which starts from the **Before** text
above and checks the result is the **After** text, so a change to any step's
behavior fails the build.

See the [cookbook](../cookbook.md#transforming-text).

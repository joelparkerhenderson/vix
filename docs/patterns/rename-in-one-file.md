# Rename a variable in one file

A local variable, a test fixture's field, a word in a document: something
that appears a handful of times in one file and should change everywhere at
once, while you watch every place it changes.

Before:

```text
let total = 0;
for n in nums {
    total += n;
}
println!("{total}");
```

## Steps

1. Put the cursor anywhere in `total`.
2. Choose **Edit → Select → Select All Occurrences**
   (`edit.select_all_occurrences`). Each `total` in the file is selected,
   each with a caret of its own, including the one inside the format string.
3. Type `sum`. Every selection is replaced as you type.
4. Press **Esc** to go back to one cursor.

After:

```text
let sum = 0;
for n in nums {
    sum += n;
}
println!("{sum}");
```

## When to use something else

- Select All Occurrences matches the text, not the symbol: it would also
  change the `total` inside `totals`, or one in an unrelated comment. Look
  over the selections before you type, or select the word itself first and
  narrow the region (see the [cookbook](../cookbook.md#put-a-cursor-on-every-regex-match-in-a-selection)).
- For a symbol used across files, with a language server running, choose
  **Tools → Language Server → Rename Symbol** (`lsp.rename`): the server
  renames only the real uses, in every file.
- For text across the workspace, use workspace search and replace: see the
  [cookbook](../cookbook.md#search-and-replace-across-the-workspace).

This pattern is run step by step by `rename_in_one_file` in
`tui/tests/integration/patterns.rs`, which starts from the **Before** text
above and checks the result is the **After** text, so a change to any step's
behavior fails the build.

See [Multiple Cursors](../multiple-cursors/index.md).

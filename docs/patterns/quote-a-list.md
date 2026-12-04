# Turn a column of words into a quoted list

You have one word per line, pasted from a spreadsheet or a terminal, and you
need them as a quoted, comma-separated list for code: an array literal, an SQL
`IN (…)`, a JSON list. Multiple cursors do it in one pass, with no regular
expression to get wrong.

Before:

```text
apple
banana
cherry
```

## Steps

1. Choose **Edit → Select → Select All** (`edit.select_all`), or select just
   the lines you want.
2. Choose **Edit → Select → Split Selection into Lines**
   (`edit.split_selection_into_lines`). Each line is now its own selection,
   with a caret of its own.
3. Choose **Edit → Surround → " Double Quotes "**
   (`edit.surround.double_quote`). Every line is wrapped in quotes, and each
   caret ends after its own closing quote.
4. Type `,`. Every line gets a comma.
5. Press **Esc** to go back to one cursor.

The lines now read:

```text
"apple",
"banana",
"cherry",
```

6. To put the list on one line, choose **Edit → Select → Select All**
   (`edit.select_all`) again and then **Edit → Lines → Join Lines**
   (`edit.join_lines`), which joins the selected lines with a space.

After:

```text
"apple", "banana", "cherry",
```

## Variations

- Choose **Edit → Surround → ' Single Quotes '**
  (`edit.surround.single_quote`) for single quotes, or leave out step 3
  and press **End** before step 4 for a bare comma-separated list.
- Leave out step 6 to keep one item per line, as `rustfmt` and Prettier
  format a long array.
- Surround on a selection that is already quoted removes the quotes, on
  every line at once, so step 3 also undoes a quoted list.

This pattern is run step by step by `quote_a_list` in
`tui/tests/integration/patterns.rs`, which starts from the **Before** text
above and checks the result is the **After** text, so a change to any step's
behavior fails the build.

See [Multiple Cursors](../multiple-cursors/index.md) and the
[cookbook](../cookbook.md#multiple-cursors).

# Editing Patterns

Patterns are small workflows that combine a few commands to do a job the
commands do not do alone: a multi-cursor edit, a macro, a sort and an
alignment in a row. Each shows the text before, the steps, and the text
after. Where the [cookbook](../cookbook.md) says which command does a job, a
pattern shows how to chain them.

Every pattern here is checked twice. `tui/tests/integration/patterns.rs`
runs its steps on its **Before** text and compares the result with its
**After** text, and `tui/tests/cookbook.rs` checks that each menu path and
action id it names is real.

- [Turn a column of words into a quoted list](quote-a-list.md): multiple
  cursors from a selection, typing at both ends of every line, then joining.
- [Tidy a block of settings](tidy-a-settings-block.md): sort, drop
  duplicates, line up the `=` signs.
- [Repeat an edit on line after line with a macro](repeat-an-edit-with-a-macro.md):
  record once, end on the next line, replay.
- [Rename a variable in one file](rename-in-one-file.md): every occurrence
  at once, and when to use the language server's rename instead.

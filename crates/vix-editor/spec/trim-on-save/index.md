# Trim Whitespace on Save

View toggle `view.trim_on_save`.

When on, saving trims trailing whitespace from every line. Toggle it from
**View → Editor → Trim Whitespace on Save** or the command palette. The
preference is the `trim_trailing_whitespace` setting (on by default), read into
`SaveOptions` by `App::save_options` and applied by `Editor::save_active`.

## The buffer matches the file (T966)

After a successful write the open buffer gets the same changes as the file,
as one undo step: the removed blanks and any added final newline. The cursor,
selection, extra carets and scroll stay on the same text. So the language
server, Local History and persistent undo all see the saved text, and undo
survives reopening the file. A failed save changes neither the buffer nor its
unsaved flag. This holds for the final newline too.

A save the user did not ask for (auto-save, both modes) leaves a line holding
a caret untrimmed, in the file and the buffer, so a space just typed is not
taken away; the next explicit save trims it. The host sets
`Flags::AUTOMATIC_SAVE` around such a save.

Tests: `tui/src/app/save_buffer_tests.rs` and
`crates/vix-editor/tests/editor_api.rs::save_options_normalize_the_written_text`.

# Final Newline on Save

View toggle `view.final_newline_on_save`.

When on, saving ensures the file ends with exactly one trailing newline. Toggle it
from **View → Editor → Final Newline on Save** or the command palette. The
preference is the `ensure_final_newline` setting (on by default), read into
`SaveOptions` by `App::save_options` and applied by `Editor::save_active`.

The newline is added to the open buffer too; see
[Trim Whitespace on Save](../trim-on-save/index.md#the-buffer-matches-the-file-t966).

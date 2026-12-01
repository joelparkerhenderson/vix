# Left Dock

Left dock: the file explorer's lazily-expanded directory tree + selection.
This crate holds that state, plus multi-selection and scroll offset.

Pure logic over `std::fs` — the host (the `vix` app) renders the tree and
routes keys/clicks/file operations; this crate owns the tree state.

## Large directories

Listing a directory is bounded, so a folder with hundreds of thousands of
direct entries never freezes the host, on startup or on any refresh. The caps
match the file finder's index (`crates/vix-palette/spec`, "File index"):

- One listing reads at most `DIR_SCAN_CAP` (150,000, the finder's
  `FILE_INDEX_CAP`) entries of a directory, through
  `Authority::read_dir_limited`; the local authority stops reading there.
- Of what it read, the entries are sorted as always (directories first, then
  case-insensitive name), dotfiles and filtered-out files dropped, and the
  first `DIR_ROW_CAP` (5,000, the finder's first pass) shown. So when the
  directory was read in full, the rows shown are exactly the first ones in
  sort order.
- When any are left out, one **"more not shown"** row follows the shown
  ones, at their depth: "… N more not shown" (`ui.explorer_more`), or, when
  the listing stopped at the scan cap and N counts only what was read,
  "… over N more not shown" (`ui.explorer_more_at_least`); every locale,
  drawn dimmed. `Explorer::hidden_at(row)` says what such a row stands for
  (`Hidden { count, at_least }`).
- That row stands for no file: `selected_node` is `None` on it, so opening,
  renaming or deleting does nothing; a range selection over it marks only
  real rows; Left on it selects its directory. A file past the cap is not
  found by `reveal`. Open a subfolder, or use the file finder, to reach it.
- `Explorer::set_dir_caps(rows, scan)` sets both caps and rebuilds (tests use
  small ones).

## See also

- [bottom-dock spec](../../vix-bottom-dock/spec/) — shared dock behavior

## Checked arithmetic

The crate follows the `rust-checked-arithmetic` spec and, outside tests, denies `arithmetic_side_effects`, `integer_division`, `modulo_arithmetic`, `as_conversions`, `indexing_slicing` and `string_slice` (RCA-ENF-3). Row selection and tree depth use `checked_*`; the old `saturating_sub` calls are gone.

| ID | Failure | Declared fallback | Why it is correct |
| -- | ------- | ----------------- | ----------------- |
| `DOCK-F1` | `len - 1` on an empty tree | row `0` | An empty tree has no row to select, and row 0 is the neutral position. |
| `DOCK-F2` | `depth + 1` does not fit | the directory is not walked deeper | A depth that cannot grow cannot be a real directory depth. |
| `DOCK-F3` | a shown or hidden count `+ 1` does not fit | `usize::MAX` | No directory listing holds that many entries; the scan cap bounds both counts far below it. |

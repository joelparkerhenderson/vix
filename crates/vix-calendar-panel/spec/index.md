# Calendar

Calendar box: the navigable month grid. It inserts a chosen date into
the editor. Open it with **Tools → Calendar…** (a toggle). Its logic lives in the
`calendar_panel` crate; the host renders the box and routes input.

Live date/time strings are **not** part of the calendar — they live in the clock
box (**Tools → Clock…**, see `crates/vix-clock-panel/spec/index.md`). The calendar is just the
month area.

## Layout

- A month header `◀  Month Year  ▶`. The `◀` / `▶` glyphs are clickable
  month-nav arrows (column 0 and column 20 of the header row). The month
  name is translated per `settings.locale` (`calendar.month_01`..
  `calendar.month_12` in `crates/vix-i18n/locales/calendar.yml`), not `jiff`'s
  locale-invariant `%B`.
- A day grid: a weekday header row, then up to six week rows. Weeks start
  on the **first weekday** (below), Monday by default. The **selected day**
  (the keyboard cursor) is reverse-highlighted; **today** is marked only when
  the displayed month is the current month.

### First weekday (T797)

The `calendar_first_weekday` setting (`config.toml`) picks the day each week
starts on: `"monday"` (the default) through `"sunday"`, or a three-letter
abbreviation (`"sun"`), in any case. It is independent of the UI language: a
German UI can start on Sunday and an English one on Monday. A config file
written before the setting existed has no such key and keeps the Monday
start; any value that is not a weekday name also means Monday. A settings
reload (**Vix → Reload Settings**, or saving `config.toml`) applies it on the
next frame, because the host reads it where it is used.

One grid drives everything. `month_grid_from(month, first)` places each date
in column `weekday_order(first)[c]`, `weekday_header(first)` rotates the
translated Monday-first names (`ui.weekdays`) into the same order, and the
host draws that grid and hit-tests mouse clicks against it, so the header
over a column, the date drawn in a cell and the date a click inserts always
agree. A month whose 1st falls late in the week opens with empty leading
cells (a click there inserts nothing) and can need a sixth week row.
Changing the first weekday never moves the selected date: the selection is a
date, not a cell. Keyboard navigation is unchanged (↑/↓ are ±7 days in any
layout), so Enter on a day inserts the same text as a click on it.

Decision: there is no menu item. The option lives in the config file, as
Vim keeps its options in `vimrc`; it is not derived from the locale.

## Navigation

- **← / →** move the selected day by one day; **↑ / ↓** by one week. The
  displayed month follows the selection.
- **Ctrl + arrows** change the month; **Ctrl + Shift + arrows** change the year.
- **Enter** inserts the selected date (locale-formatted) and closes the box.
- **Esc** / **q** close the box. Opening always snaps back to the present month.

## Mouse

- Clicking `◀` / `▶` pages the month.
- Clicking a day cell (cells are three columns wide; week rows start at row 2)
  inserts that date, locale-formatted. The box stays open so several days can be
  picked.
- A click outside the box closes it.

## As implemented in Vix

`calendar_panel` is pure logic over `jiff`: `now_local`, the `Calendar`
navigation state (`move_days`/`move_months`/`move_years`, `selected`,
`selected_formatted`, `reset`, `title`), and `month_grid` (a `MonthGrid` of
optional day numbers, with `today` set only for the current month; `month_grid_from`
is the same for any first weekday, with `weekday_order`, `weekday_header`,
`parse_first_weekday`, `Calendar::grid_from` and `Calendar::select` beside it). The host owns
the `Visible::CALENDAR` flag, the `Calendar` state, the `tools.calendar` toggle, key/mouse
routing, and `draw_calendar`. See `crates/vix-calendar-panel/spec/index.md`.

## Checked arithmetic

The crate follows the `rust-checked-arithmetic` spec and, outside tests, denies `arithmetic_side_effects`, `integer_division`, `modulo_arithmetic`, `as_conversions`, `indexing_slicing` and `string_slice` (RCA-ENF-3). Moving the selection builds a `Span` with `try_*` and adds it with `checked_add`; the old `saturating_*` calls are gone, and the week grid uses `get_mut`. A span the date library refuses (for example `i64::MAX` days) is an input error: `move_days`, `move_months`, `move_years`, `next_month` and `prev_month` return `Err(MoveError::InvalidSpan { figure })` and leave the selection alone. A valid span that would leave the calendar's own limits stops at the current selection, the declared boundary of navigation.

| ID | Failure | Declared fallback | Why it is correct |
| -- | ------- | ----------------- | ----------------- |
| `CAL-F1` | A valid span would take the date past the calendar's limits | the selection stays where it is | The limits are the end of the calendar, like the last row of a list. |
| `CAL-F2` | A week column count does not fit | the end of the week | The grid has seven columns. |

//! Vix Calendar: the navigable month grid shown in Vix's calendar box. See
//! `spec/index.md`.
//!
//! This crate is pure logic over [`jiff`] — it computes a day grid but does no
//! rendering, so the host draws it in whatever style it likes and the logic
//! stays unit-testable without a terminal. The live date/time strings (local,
//! UTC, ISO week, active zone) moved to `vix-clock-panel`.
//!
//! Two layers: [`month_grid_from`] is a pure function from a date and a first
//! weekday to a grid of day numbers ([`month_grid`] is its Monday-first form,
//! and [`weekday_header`] lays out the matching weekday row); [`Calendar`] adds the keyboard cursor and the shown
//! month on top, keeping them in lockstep (the shown month is always the month
//! of the selected day). All date moves use saturating arithmetic so paging past
//! `jiff`'s supported range clamps instead of panicking.
//!
//! # Examples
//! ```
//! use jiff::civil::date;
//! let grid = vix_calendar_panel::month_grid(date(2024, 2, 10));
//! // February 2024 (leap year) starts on a Thursday: column 3, Monday first.
//! assert_eq!(grid.weeks[0][3], Some(1));
//! assert_eq!(grid.weeks.last().unwrap().iter().flatten().max(), Some(&29));
//! ```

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

// Shared workspace i18n: brings `t!` into scope unqualified and surfaces the
// translation lookup fns at this crate root (see the vix_i18n crate). T566:
// `title()` used `strftime("%B %Y")`, and `%B` isn't locale-aware without
// the (unused) `jiff-icu` feature, so the month name was always English.
#[macro_use]
extern crate vix_i18n;
vix_i18n::surface!();

use jiff::civil::{Date, Weekday};
use jiff::{Span, ZonedDateTime};

/// Current time in the system's local time zone.
#[must_use]
pub fn now_local() -> ZonedDateTime {
    ZonedDateTime::now()
}

/// The first day of the month containing `date`.
#[expect(
    clippy::expect_used,
    reason = "invariant established earlier in this function"
)]
fn first_of_month(date: Date) -> Date {
    Date::new(date.year(), date.month(), 1).expect("first of month is always valid")
}

/// A month laid out as weeks of seven optional day numbers, starting on the
/// first weekday it was built with (Monday for [`month_grid`]).
/// `None` marks padding cells before the 1st and after the last day.
pub struct MonthGrid {
    /// Rows of the grid, each a week of seven cells (first weekday first); `None` cells
    /// are padding before the 1st and after the last day.
    pub weeks: Vec<[Option<u8>; 7]>,
    /// Day-of-month of "today", set only when this grid's month is the actual
    /// current local month; otherwise `None` (so a navigated-to month has no
    /// highlight).
    pub today: Option<u8>,
}

/// Build the Monday-first day grid for the month containing `month` (any day
/// within it). Highlights today only when that month is the current local
/// month. Same as [`month_grid_from`] with [`Weekday::Monday`].
#[must_use]
pub fn month_grid(month: Date) -> MonthGrid {
    month_grid_from(month, Weekday::Monday)
}

/// Build the day grid for the month containing `month` (any day within it),
/// each week starting on `first` (T797). Column `c` of every week holds
/// dates whose weekday is `weekday_order(first)[c]`, the same order
/// [`weekday_header`] labels. Highlights today only when that month is the
/// current local month.
///
/// ```
/// use jiff::civil::{Weekday, date};
/// // 1 May 2026 is a Friday: column 5 with a Sunday start, 6 with Saturday.
/// let sunday = vix_calendar_panel::month_grid_from(date(2026, 5, 1), Weekday::Sunday);
/// assert_eq!(sunday.weeks[0][5], Some(1));
/// let saturday = vix_calendar_panel::month_grid_from(date(2026, 5, 1), Weekday::Saturday);
/// assert_eq!(saturday.weeks[0][6], Some(1));
/// assert_eq!(saturday.weeks.len(), 6);
/// ```
#[must_use]
pub fn month_grid_from(month: Date, first: Weekday) -> MonthGrid {
    grid_at(month, first, now_local().date())
}

/// [`month_grid_from`] with "today" given, so tests do not depend on the clock.
fn grid_at(month: Date, first_weekday: Weekday, now: Date) -> MonthGrid {
    let first = first_of_month(month);
    // 0..=6: how many days after the week's first weekday the 1st falls, which
    // is the column it lands in.
    let lead = usize::try_from(first.weekday().since(first_weekday)).unwrap_or(0);
    let days = u8::try_from(first.days_in_month()).unwrap_or(0);

    // "Today" is marked only for the real current month, so a navigated-to
    // month shows no stray marker.
    let today = (now.year() == first.year() && now.month() == first.month())
        .then_some(u8::try_from(now.day()).unwrap_or(0));

    let mut weeks: Vec<[Option<u8>; 7]> = Vec::new();
    let mut week = [None; 7];
    let mut col = lead;
    for day in 1..=days {
        if let Some(slot) = week.get_mut(col) {
            *slot = Some(day);
        }
        // CAL-F2: a column that does not fit ends the week.
        col = col.checked_add(1).unwrap_or(7);
        if col == 7 {
            weeks.push(week);
            week = [None; 7];
            col = 0;
        }
    }
    if col != 0 {
        weeks.push(week);
    }
    MonthGrid { weeks, today }
}

/// The seven weekdays in the order a week starting on `first` shows them.
#[must_use]
pub fn weekday_order(first: Weekday) -> [Weekday; 7] {
    let mut order = [first; 7];
    let mut day = first;
    for slot in &mut order {
        *slot = day;
        day = day.next();
    }
    order
}

/// Read the `calendar_first_weekday` setting (T797): an English weekday name or
/// its three-letter abbreviation, in any case (`"sunday"`, `"Sat"`). Anything
/// else is Monday, the start Vix always had, so a setting that is missing or
/// mistyped keeps the old layout.
#[must_use]
pub fn parse_first_weekday(name: &str) -> Weekday {
    match name.trim().to_ascii_lowercase().as_str() {
        "tuesday" | "tue" => Weekday::Tuesday,
        "wednesday" | "wed" => Weekday::Wednesday,
        "thursday" | "thu" => Weekday::Thursday,
        "friday" | "fri" => Weekday::Friday,
        "saturday" | "sat" => Weekday::Saturday,
        "sunday" | "sun" => Weekday::Sunday,
        _ => Weekday::Monday,
    }
}

/// The weekday header row for a week starting on `first`: the translated
/// Monday-first abbreviations (`ui.weekdays`, seven space-separated names)
/// rotated so they label the columns of [`month_grid_from`] with the same
/// `first`. A translation that does not hold exactly seven names is shown
/// as written.
#[must_use]
pub fn weekday_header(first: Weekday) -> String {
    rotate_header(&t!("ui.weekdays"), first)
}

/// Rotate a Monday-first, space-separated list of seven weekday names to
/// start on `first`.
fn rotate_header(monday_first: &str, first: Weekday) -> String {
    let mut names: Vec<&str> = monday_first.split_whitespace().collect();
    if names.len() != 7 {
        return monday_first.to_string();
    }
    names.rotate_left(usize::try_from(first.to_monday_zero_offset()).unwrap_or(0));
    names.join(" ")
}

/// Why a calendar move was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum MoveError {
    /// The amount is not a span the date library accepts.
    InvalidSpan {
        /// The unit that was out of range (`days`, `months` or `years`).
        figure: &'static str,
    },
}

impl std::fmt::Display for MoveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidSpan { figure } => write!(f, "{figure}: not a valid span"),
        }
    }
}

impl std::error::Error for MoveError {}

/// The calendar box's month view and its navigation state. The displayed month
/// is independent of the live clock, so the user can page back and forth with
/// [`Calendar::prev_month`] / [`Calendar::next_month`] while the date/time area
/// keeps showing the present.
pub struct Calendar {
    /// First day of the month currently displayed. Invariant: always equals
    /// `first_of_month(selected)` (restored by `sync_shown` after every move).
    shown: Date,
    /// The selected day (the keyboard cursor). The displayed month follows it.
    selected: Date,
}

/// Same as [`Calendar::new`] (the current local month, today selected).
impl Default for Calendar {
    fn default() -> Self {
        Calendar::new()
    }
}

impl Calendar {
    /// A calendar showing the current local month, with today selected.
    #[must_use]
    pub fn new() -> Self {
        let today = now_local().date();
        Calendar {
            shown: first_of_month(today),
            selected: today,
        }
    }

    /// Move the selection by `span`; the view follows. A span jiff refuses is
    /// an invalid input: it is an error and the selection stays. A move that
    /// would leave the calendar's limits stops at the selection (`CAL-F1`: the
    /// limits are a boundary of valid navigation, not a value for an input).
    fn shift(
        &mut self,
        span: Result<Span, jiff::Error>,
        figure: &'static str,
    ) -> Result<(), MoveError> {
        let span = span.map_err(|_| MoveError::InvalidSpan { figure })?;
        if let Ok(next) = self.selected.checked_add(span) {
            self.selected = next;
        }
        self.sync_shown();
        Ok(())
    }

    /// Keep the displayed month in sync with the selected day.
    fn sync_shown(&mut self) {
        self.shown = first_of_month(self.selected);
    }

    /// Move the selection by `days` (negative = earlier); the view follows.
    ///
    /// # Errors
    /// [`MoveError::InvalidSpan`] if `days` is not a span jiff accepts.
    pub fn move_days(&mut self, days: i64) -> Result<(), MoveError> {
        self.shift(Span::new().try_days(days), "days")
    }

    /// Move the selection by `months` (negative = earlier); the view follows.
    ///
    /// # Errors
    /// [`MoveError::InvalidSpan`] if `months` is not a span jiff accepts.
    pub fn move_months(&mut self, months: i64) -> Result<(), MoveError> {
        self.shift(Span::new().try_months(months), "months")
    }

    /// Move the selection by `years` (negative = earlier); the view follows.
    ///
    /// # Errors
    /// [`MoveError::InvalidSpan`] if `years` is not a span jiff accepts.
    pub fn move_years(&mut self, years: i64) -> Result<(), MoveError> {
        self.shift(Span::new().try_years(years), "years")
    }

    /// Select `date`; the displayed month follows (T797).
    pub fn select(&mut self, date: Date) {
        self.selected = date;
        self.sync_shown();
    }

    /// The selected date.
    #[must_use]
    pub fn selected(&self) -> Date {
        self.selected
    }

    /// The selected day-of-month, only when the selection is in the displayed
    /// month (so the host can highlight that cell).
    #[must_use]
    pub fn selected_day_in_shown(&self) -> Option<u8> {
        (self.selected.year() == self.shown.year() && self.selected.month() == self.shown.month())
            .then_some(u8::try_from(self.selected.day()).unwrap_or(0))
    }

    /// The selected date formatted with a `strftime` `pattern`.
    #[must_use]
    pub fn selected_formatted(&self, pattern: &str) -> String {
        self.selected.strftime(pattern).to_string()
    }

    /// Move the view (and selection) to the next month.
    ///
    /// # Errors
    /// As [`Calendar::move_months`].
    pub fn next_month(&mut self) -> Result<(), MoveError> {
        self.move_months(1)
    }

    /// Move the view (and selection) to the previous month.
    ///
    /// # Errors
    /// As [`Calendar::move_months`].
    pub fn prev_month(&mut self) -> Result<(), MoveError> {
        self.move_months(-1)
    }

    /// Snap the view and selection back to today.
    pub fn reset(&mut self) {
        let today = now_local().date();
        self.selected = today;
        self.shown = first_of_month(today);
    }

    /// First day of the displayed month.
    #[must_use]
    pub fn shown_month(&self) -> Date {
        self.shown
    }

    /// Month-and-year heading for the displayed month, e.g. `June 2026`
    /// (the month name translated per the active locale; T566 — `jiff`'s
    /// `%B` isn't locale-aware without the `jiff-icu` feature, which this
    /// crate doesn't pull in).
    #[must_use]
    pub fn title(&self) -> String {
        let key = format!("calendar.month_{:02}", self.shown.month());
        format!("{} {}", t!(&key), self.shown.year())
    }

    /// Day grid for the displayed month (today highlighted only if it is the
    /// current local month).
    #[must_use]
    pub fn grid(&self) -> MonthGrid {
        month_grid(self.shown)
    }

    /// Day grid for the displayed month with weeks starting on `first` (T797);
    /// see [`month_grid_from`].
    #[must_use]
    pub fn grid_from(&self, first: Weekday) -> MonthGrid {
        month_grid_from(self.shown, first)
    }

    /// Format day-of-month `day` in the displayed month with a `strftime`
    /// `pattern` (e.g. `"%Y-%m-%d"`). Returns `None` if `day` is not a valid day
    /// of the displayed month. The host chooses the pattern (e.g. per locale).
    #[must_use]
    pub fn format_day(&self, day: u8, pattern: &str) -> Option<String> {
        let date = Date::new(
            self.shown.year(),
            self.shown.month(),
            i8::try_from(day).ok()?,
        )
        .ok()?;
        Some(date.strftime(pattern).to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_has_valid_day_count() {
        let count = month_grid(now_local().date())
            .weeks
            .iter()
            .flatten()
            .filter(|c| c.is_some())
            .count();
        assert!((28..=31).contains(&count), "days in month: {count}");
    }

    #[test]
    fn current_month_highlights_today_others_do_not() {
        let mut cal = Calendar::new();
        assert!(cal.grid().today.is_some(), "current month highlights today");
        cal.next_month().unwrap();
        assert!(cal.grid().today.is_none(), "a future month has no today");
        cal.prev_month().unwrap();
        assert!(cal.grid().today.is_some(), "back to the current month");
    }

    #[test]
    fn format_day_uses_the_displayed_month() {
        let cal = Calendar::new();
        let first = cal.shown_month();
        let got = cal.format_day(15, "%Y-%m-%d").unwrap();
        assert_eq!(got, format!("{:04}-{:02}-15", first.year(), first.month()));
        // Day 0 is never valid.
        assert!(cal.format_day(0, "%Y-%m-%d").is_none());
    }

    #[test]
    fn navigation_wraps_year_boundaries() {
        let mut cal = Calendar::new();
        let start = cal.shown_month();
        for _ in 0..12 {
            cal.next_month().unwrap();
        }
        let after = cal.shown_month();
        assert_eq!(after.year(), start.year() + 1);
        assert_eq!(after.month(), start.month());
        cal.reset();
        assert_eq!(cal.shown_month(), start);
    }

    #[test]
    fn title_uses_the_translated_month_name() {
        // T566 regression: `title()` used to hardcode `strftime("%B %Y")`,
        // which is always English. Navigate to a known month (January) so
        // the exact string is predictable regardless of when this test
        // runs, then check it under a few different locales.
        //
        // The active locale is process-global; no other test in this crate
        // asserts on translated text, so this set/assert/restore is safe
        // from racing anything else in the same test binary.
        let mut cal = Calendar::new();
        while cal.shown_month().month() != 1 {
            cal.next_month().unwrap();
        }
        let year = cal.shown_month().year();

        rust_i18n::set_locale("en");
        assert_eq!(cal.title(), format!("January {year}"));
        rust_i18n::set_locale("de");
        assert_eq!(cal.title(), format!("Januar {year}"));
        rust_i18n::set_locale("ja");
        assert_eq!(cal.title(), format!("1月 {year}"));
        rust_i18n::set_locale("en");
    }

    #[test]
    fn an_invalid_span_is_an_error_and_leaves_the_selection() {
        let mut cal = Calendar::new();
        let before = cal.selected();
        assert_eq!(
            cal.move_days(i64::MAX),
            Err(MoveError::InvalidSpan { figure: "days" })
        );
        assert_eq!(
            cal.move_months(i64::MIN),
            Err(MoveError::InvalidSpan { figure: "months" })
        );
        assert_eq!(
            cal.move_years(i64::MAX),
            Err(MoveError::InvalidSpan { figure: "years" })
        );
        assert_eq!(cal.selected(), before);
        assert_eq!(
            MoveError::InvalidSpan { figure: "days" }.to_string(),
            "days: not a valid span"
        );
    }

    const ALL: [Weekday; 7] = [
        Weekday::Monday,
        Weekday::Tuesday,
        Weekday::Wednesday,
        Weekday::Thursday,
        Weekday::Friday,
        Weekday::Saturday,
        Weekday::Sunday,
    ];

    /// Every cell of `grid` (for `month`, built with `first`), as dates
    /// with their row and column.
    fn cells(grid: &MonthGrid, month: Date) -> Vec<(usize, usize, Date)> {
        let mut out = Vec::new();
        for (row, week) in grid.weeks.iter().enumerate() {
            for (col, cell) in week.iter().enumerate() {
                if let Some(d) = cell {
                    let date = Date::new(month.year(), month.month(), i8::try_from(*d).unwrap());
                    out.push((row, col, date.unwrap()));
                }
            }
        }
        out
    }

    #[test]
    fn every_first_weekday_puts_each_date_under_its_own_weekday() {
        // T797: all seven offsets, over a whole year so every month start
        // meets every first weekday.
        let now = jiff::civil::date(2000, 1, 1);
        for first in ALL {
            let order = weekday_order(first);
            assert_eq!(order[0], first);
            for m in 1..=12 {
                let month = jiff::civil::date(2026, m, 1);
                let grid = grid_at(month, first, now);
                let all = cells(&grid, month);
                assert_eq!(all.len(), usize::try_from(month.days_in_month()).unwrap());
                for (row, col, date) in &all {
                    assert_eq!(date.weekday(), order[*col], "{first:?} {date}");
                    // Each row is one week: the row is the week count since
                    // the first column of row 0.
                    let lead = usize::try_from(month.weekday().since(first)).unwrap();
                    let index = usize::try_from(date.day() - 1).unwrap() + lead;
                    assert_eq!((*row, *col), (index / 7, index % 7), "{first:?} {date}");
                }
                // Leading cells before the 1st are empty, and the 1st
                // follows them.
                let lead = usize::try_from(month.weekday().since(first)).unwrap();
                assert!(grid.weeks[0][..lead].iter().all(Option::is_none));
                assert_eq!(grid.weeks[0][lead], Some(1));
                assert!(grid.weeks.iter().all(|w| w.iter().any(Option::is_some)));
            }
        }
    }

    #[test]
    fn the_offset_for_each_first_weekday_and_a_sixth_row() {
        // 1 May 2026 is a Friday and May has 31 days.
        let may = jiff::civil::date(2026, 5, 1);
        let now = jiff::civil::date(2000, 1, 1);
        let expect = [
            (Weekday::Monday, 4, 5),
            (Weekday::Tuesday, 3, 5),
            (Weekday::Wednesday, 2, 5),
            (Weekday::Thursday, 1, 5),
            (Weekday::Friday, 0, 5),
            (Weekday::Saturday, 6, 6),
            (Weekday::Sunday, 5, 6),
        ];
        for (first, lead, rows) in expect {
            let grid = grid_at(may, first, now);
            assert_eq!(grid.weeks[0][lead], Some(1), "{first:?}");
            assert_eq!(grid.weeks.len(), rows, "{first:?}");
            assert_eq!(grid.weeks.last().unwrap().iter().flatten().max(), Some(&31));
        }
        // The Monday form is unchanged.
        assert_eq!(
            month_grid(may).weeks,
            grid_at(may, Weekday::Monday, may).weeks
        );
        // Today is marked in its own month only.
        assert_eq!(
            grid_at(may, Weekday::Sunday, jiff::civil::date(2026, 5, 9)).today,
            Some(9)
        );
        assert_eq!(
            grid_at(may, Weekday::Sunday, jiff::civil::date(2026, 6, 9)).today,
            None
        );
    }

    #[test]
    fn the_header_rotates_with_the_first_weekday() {
        let names = "Mo Tu We Th Fr Sa Su";
        assert_eq!(rotate_header(names, Weekday::Monday), names);
        assert_eq!(
            rotate_header(names, Weekday::Sunday),
            "Su Mo Tu We Th Fr Sa"
        );
        assert_eq!(
            rotate_header(names, Weekday::Saturday),
            "Sa Su Mo Tu We Th Fr"
        );
        assert_eq!(
            rotate_header(names, Weekday::Wednesday),
            "We Th Fr Sa Su Mo Tu"
        );
        // Each header name sits over the column of its weekday.
        for first in ALL {
            let header = rotate_header(names, first);
            let order = weekday_order(first);
            for (col, name) in header.split(' ').enumerate() {
                let monday_index = usize::try_from(order[col].to_monday_zero_offset()).unwrap();
                assert_eq!(name, names.split(' ').nth(monday_index).unwrap());
            }
        }
        // A translation without seven names is left alone.
        assert_eq!(rotate_header("a b", Weekday::Sunday), "a b");
    }

    #[test]
    fn the_setting_names_every_weekday_and_falls_back_to_monday() {
        for (name, day) in [
            ("monday", Weekday::Monday),
            ("Tuesday", Weekday::Tuesday),
            ("wed", Weekday::Wednesday),
            ("THURSDAY", Weekday::Thursday),
            ("fri", Weekday::Friday),
            (" saturday ", Weekday::Saturday),
            ("sun", Weekday::Sunday),
            ("", Weekday::Monday),
            ("someday", Weekday::Monday),
        ] {
            assert_eq!(parse_first_weekday(name), day, "{name:?}");
        }
    }

    #[test]
    fn select_moves_the_shown_month() {
        let mut cal = Calendar::new();
        cal.select(jiff::civil::date(2026, 5, 31));
        assert_eq!(cal.shown_month(), jiff::civil::date(2026, 5, 1));
        assert_eq!(cal.selected_day_in_shown(), Some(31));
        assert_eq!(cal.grid_from(Weekday::Sunday).weeks.len(), 6);
    }

    #[test]
    fn a_move_past_the_calendar_limits_stops_there() {
        let mut cal = Calendar::new();
        // Far past the last date jiff supports: a valid span, an impossible date.
        cal.move_years(9_000).unwrap();
        let before = cal.selected();
        cal.move_years(9_000).unwrap();
        assert_eq!(
            cal.selected(),
            before,
            "CAL-F1: the selection stays at the limit"
        );
    }
}

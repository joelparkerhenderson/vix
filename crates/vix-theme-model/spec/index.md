# Theme Model

The Vix theme model: the JSON theme model, ratatui styles, and theme loading.

Every theme is a JSON [`CustomTheme`] with per-region colors and font
attributes (see `crates/vix-theme/spec/index.md`). There is always exactly one active theme;
the bundled `Dark` and `Light` themes (from `tui/themes/dark.json` /
`tui/themes/light.json`) are just ordinary themes the host ships. The style
helpers ([`fg`], [`bg`], [`region_base`], …) read the active theme.
[`theme_names`] produces the de-duplicated, sorted list for the View → Theme
submenu.

Theme names are plain strings (also the value persisted in settings), so this
crate stays free of any localization dependency.

## Following the terminal (`theme = "auto"`, T579)

`background` is the pure half of `theme = "auto"`: `parse_osc11_reply` (an OSC 11
`rgb:` reply, 1–4 hex digits per component), `from_colorfgbg`, `classify` (Rec. 709
luminance), `set_detected`/`detected` (the session's one answer) and `resolve_theme`
(`"auto"` → `theme_light` or `theme_dark`; dark when nothing was detected). The
terminal I/O that asks lives in the binary.

## State colors and contrast

A theme's optional `"semantic"` section ([`SemanticColors`]) colors UI states:
`dim` (de-emphasized text), the diagnostic severities `error`, `warning`,
`info` and `hint`, and the version-control states `added`, `modified`,
`deleted`, `renamed` and `conflicted`. [`semantic`] returns the active
theme's color for a [`Semantic`] state, `None` when unset (the host then uses
its built-in color). When `dim` is set, [`dim`], [`title`]`(false)` and
[`region_title`]`(_, false)` draw in that color instead of adding the
terminal's dim attribute, whose real color each terminal picks; so a
high-contrast theme's de-emphasized text has a contrast it can promise.
[`syntax_theme`] also hands the `dim` color to the editor as `org.markup`,
so Org's dimmed markup (link brackets, `#+` keyword and comment lines) uses
it too instead of the dim attribute. An
empty section is not written back by [`to_json`].

[`contrast_ratio`] is the WCAG 2 contrast ratio of two colors (1 to 21), used
to hold the bundled High Contrast theme to 7:1 for every pair it draws
(`spec/accessibility`).

## See also

- [theme spec](../../vix-theme/spec/) — shared theme model
- [accessibility spec](../../../spec/accessibility/index.md) — contrast and color-only rules

## Checked arithmetic

The crate follows the `rust-checked-arithmetic` spec and, outside tests, denies `arithmetic_side_effects`, `integer_division`, `modulo_arithmetic`, `as_conversions`, `indexing_slicing` and `string_slice` (RCA-ENF-3). `to_json` returns `Result<String, serde_json::Error>` instead of an empty string when serialization fails, so a theme is never saved as an empty file; the theme editor reports the error. The OSC 11 reply parser splits on `rgb:` with `split_once` and scales each component with `checked_*` (a reply that does not fit is `None`). The color-distance and grey-ramp arithmetic are plain under `RCA-EXC-2` expectations with their bounds.

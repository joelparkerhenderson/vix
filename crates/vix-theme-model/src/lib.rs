//! The Vix theme model.
//!
//! Every theme is a JSON [`CustomTheme`] with per-region colors and font
//! attributes (see `spec/index.md`). There is always exactly one active theme;
//! the bundled `Dark` and `Light` themes (from `tui/themes/dark.json` /
//! `tui/themes/light.json`) are just ordinary themes the host ships. The style
//! helpers ([`fg`], [`bg`], [`region_base`], …) read the active theme.
//! [`theme_names`] produces the de-duplicated, sorted list for the View → Theme
//! submenu.
//!
//! Theme names are plain strings (also the value persisted in settings), so this
//! crate stays free of any localization dependency.
//!
//! The active theme lives in a process-global `RwLock` (`CUSTOM`), so the style
//! helpers are free functions callable from any render path with no handle to
//! thread through. Every color accessor degrades to a built-in dark fallback
//! when no theme is active or a slot is unset, so rendering never fails.
//! Submodules: [`background`] (the background-picker model) and
//! [`single_color`] (the single-color picker model). Spec:
//! `crates/vix-theme-model/spec/index.md`.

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

pub mod background;
pub mod single_color;

use std::path::Path;
use std::sync::{RwLock, RwLockReadGuard, RwLockWriteGuard};

use ratatui::style::{Color, Modifier, Style};
use serde::{Deserialize, Serialize};

// Ultimate fallbacks used only before a theme is loaded, or for a theme that
// leaves the editor foreground/background unset. They match the bundled `Dark`.
/// Fallback editor foreground (light gray, as in the bundled `Dark` theme).
const FALLBACK_FG: Color = Color::Rgb(215, 215, 215);
/// Fallback editor background (dark gray, as in the bundled `Dark` theme).
const FALLBACK_BG: Color = Color::Rgb(40, 40, 40);

/// Read-lock [`CUSTOM`], recovering from poisoning instead of panicking (Run
/// H, T534): a panic anywhere else while holding this lock — in a test, or in
/// production — would otherwise permanently poison this process-wide static,
/// and [`fg`]/[`bg`] alone are called on essentially every frame render, so
/// every subsequent call would panic too. The guarded value can never itself
/// be left inconsistent by a panicking writer (every write here is one plain
/// assignment, see [`set_custom`]), so recovering it is safe, not just
/// convenient — mirrors the same pattern already used by `vix-clipboard`,
/// `vix-terminal`, and the `Arc<Mutex<Child>>` sites in the app shell.
fn read() -> RwLockReadGuard<'static, Option<CustomTheme>> {
    CUSTOM
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Write-lock [`CUSTOM`]; see [`read`] for why poisoning is recovered from
/// rather than panicked on.
fn write() -> RwLockWriteGuard<'static, Option<CustomTheme>> {
    CUSTOM
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Primary foreground: the active theme's editor foreground (or the dark default).
#[must_use]
pub fn fg() -> Color {
    read()
        .as_ref()
        .and_then(|c| c.editor.foreground)
        .map_or(FALLBACK_FG, rgb)
}

/// Primary background: the active theme's editor background (or the dark default).
#[must_use]
pub fn bg() -> Color {
    read()
        .as_ref()
        .and_then(|c| c.editor.background)
        .map_or(FALLBACK_BG, rgb)
}

/// The base style: theme foreground on theme background. Used to paint the whole
/// frame so every pane shares the same background.
#[must_use]
pub fn base() -> Style {
    Style::default().fg(fg()).bg(bg())
}

/// Style for panel titles/borders. A focused title is plain (full intensity) and
/// an unfocused one is dimmed (see [`dim`]).
#[must_use]
pub fn title(focused: bool) -> Style {
    if focused {
        Style::default().fg(fg())
    } else {
        dimmed(fg())
    }
}

/// `color` de-emphasized: the theme's own [`Semantic::Dim`] color when it
/// sets one (a high-contrast theme does, so the result has a known,
/// checkable contrast), else `color` with the terminal's dim attribute,
/// whose real color each terminal picks.
fn dimmed(color: Color) -> Style {
    match semantic(Semantic::Dim) {
        Some(dim) => Style::default().fg(dim),
        None => Style::default().fg(color).add_modifier(Modifier::DIM),
    }
}

/// Style for a `region`'s panel title/border: the region's foreground, dimmed
/// when unfocused. Keeps borders matching panes whose colors differ from the
/// editor's.
#[must_use]
pub fn region_title(region: Region, focused: bool) -> Style {
    if focused {
        Style::default().fg(region_fg(region))
    } else {
        dimmed(region_fg(region))
    }
}

/// Style for the active selection (reversed video; the one allowed exception to
/// the no-reversed-text rule).
#[must_use]
pub fn selected() -> Style {
    Style::default().add_modifier(Modifier::REVERSED)
}

/// Dimmed foreground for secondary/hint text: the theme's
/// [`Semantic::Dim`] color when it sets one, else the foreground with the
/// terminal's dim attribute.
#[must_use]
pub fn dim() -> Style {
    dimmed(fg())
}

// ===========================================================================
// Theme model (per-region RGB), loaded from JSON. See spec/index.md.
// ===========================================================================

/// An `[R, G, B]` color, 0-255 per channel.
pub type Rgb = [u8; 3];

/// A themeable UI region.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Region {
    /// The top menu bar.
    MenuBar,
    /// The bottom status bar.
    StatusBar,
    /// The left dock (file explorer).
    LeftDock,
    /// The right dock (message drawer).
    RightDock,
    /// The center editor.
    Editor,
}

/// Foreground/background colors and font attributes for a region (each optional;
/// a missing value falls back to the primary editor color).
#[derive(Deserialize, Serialize, Clone, Default)]
#[non_exhaustive]
pub struct RegionColors {
    /// Foreground color.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub foreground: Option<Rgb>,
    /// Background color.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<Rgb>,
    /// `"normal"` (default) or `"italic"`.
    #[serde(
        rename = "font-style",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub font_style: Option<String>,
    /// `"normal"` (default) or `"bold"`.
    #[serde(
        rename = "font-weight",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub font_weight: Option<String>,
}

/// Editor colors, including an optional cursor color and font attributes.
#[derive(Deserialize, Serialize, Clone, Default)]
#[non_exhaustive]
pub struct EditorColors {
    /// Text foreground.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub foreground: Option<Rgb>,
    /// Editor background.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<Rgb>,
    /// Cursor color.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<Rgb>,
    /// `"normal"` (default) or `"italic"`.
    #[serde(
        rename = "font-style",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub font_style: Option<String>,
    /// `"normal"` (default) or `"bold"`.
    #[serde(
        rename = "font-weight",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub font_weight: Option<String>,
}

/// Optional syntax-highlight colors.
#[derive(Deserialize, Serialize, Clone, Default)]
#[non_exhaustive]
pub struct SyntaxColors {
    /// Keywords.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keyword: Option<Rgb>,
    /// String literals.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub string: Option<Rgb>,
    /// Comments.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment: Option<Rgb>,
    /// Numeric literals.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number: Option<Rgb>,
}

/// Colors for states the UI shows (dimmed text, diagnostics, version-control
/// changes), each optional: an unset one keeps Vix's built-in color (or, for
/// `dim`, the terminal's dim attribute). A high-contrast theme sets them all
/// so every color it shows has a known contrast against its background.
#[derive(Deserialize, Serialize, Clone, Default)]
#[non_exhaustive]
pub struct SemanticColors {
    /// De-emphasized text: hints, line numbers, unfocused borders.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dim: Option<Rgb>,
    /// Error diagnostics.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<Rgb>,
    /// Warning diagnostics.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<Rgb>,
    /// Information diagnostics.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub info: Option<Rgb>,
    /// Hint diagnostics.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<Rgb>,
    /// Added lines and files (also covered lines in the coverage gutter).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub added: Option<Rgb>,
    /// Modified lines and files (also partly covered lines).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modified: Option<Rgb>,
    /// Deleted lines and files (also uncovered lines).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deleted: Option<Rgb>,
    /// Renamed files.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub renamed: Option<Rgb>,
    /// Files with merge conflicts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conflicted: Option<Rgb>,
}

/// One of the states [`SemanticColors`] colors.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum Semantic {
    /// De-emphasized text.
    Dim,
    /// An error diagnostic.
    Error,
    /// A warning diagnostic.
    Warning,
    /// An information diagnostic.
    Info,
    /// A hint diagnostic.
    Hint,
    /// An added line or file.
    Added,
    /// A modified line or file.
    Modified,
    /// A deleted line or file.
    Deleted,
    /// A renamed file.
    Renamed,
    /// A file with merge conflicts.
    Conflicted,
}

impl SemanticColors {
    /// The color this theme sets for `state`, if any.
    #[must_use]
    pub fn get(&self, state: Semantic) -> Option<Rgb> {
        match state {
            Semantic::Dim => self.dim,
            Semantic::Error => self.error,
            Semantic::Warning => self.warning,
            Semantic::Info => self.info,
            Semantic::Hint => self.hint,
            Semantic::Added => self.added,
            Semantic::Modified => self.modified,
            Semantic::Deleted => self.deleted,
            Semantic::Renamed => self.renamed,
            Semantic::Conflicted => self.conflicted,
        }
    }
}

/// The active theme's color for `state`, or `None` when no theme is active
/// or it leaves the state unset (the caller then uses its built-in color).
#[must_use]
pub fn semantic(state: Semantic) -> Option<Color> {
    read().as_ref().and_then(|c| c.semantic.get(state)).map(rgb)
}

/// The WCAG 2 contrast ratio of two colors, from 1 (none) to 21 (black on
/// white): the relative luminances' `(lighter + 0.05) / (darker + 0.05)`.
/// WCAG AAA asks for 7 for normal text, AA for 4.5.
#[must_use]
pub fn contrast_ratio(a: Rgb, b: Rgb) -> f64 {
    let (la, lb) = (relative_luminance(a), relative_luminance(b));
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// The WCAG 2 relative luminance of an sRGB color, 0 (black) to 1 (white).
fn relative_luminance(c: Rgb) -> f64 {
    let channel = |v: u8| {
        let s = f64::from(v) / 255.0;
        if s <= 0.040_45 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    let [r, g, b] = c;
    0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)
}

/// A theme loaded from a JSON file (bundled in the binary or installed in
/// `~/.config/vix/themes/`).
#[derive(Deserialize, Serialize, Clone)]
#[non_exhaustive]
pub struct CustomTheme {
    /// Display name (also the value persisted in settings).
    pub name: String,
    /// Menu-bar colors.
    #[serde(rename = "menu-bar", default)]
    pub menu_bar: RegionColors,
    /// Status-bar colors.
    #[serde(rename = "status-bar", default)]
    pub status_bar: RegionColors,
    /// Left-dock (explorer) colors.
    #[serde(rename = "left-dock", default)]
    pub left_dock: RegionColors,
    /// Right-dock (messages) colors.
    #[serde(rename = "right-dock", default)]
    pub right_dock: RegionColors,
    /// Editor colors.
    #[serde(default)]
    pub editor: EditorColors,
    /// Syntax colors.
    #[serde(default)]
    pub syntax: SyntaxColors,
    /// Colors for UI states (dimmed text, diagnostics, version control).
    #[serde(default, skip_serializing_if = "SemanticColors::is_empty")]
    pub semantic: SemanticColors,
}

impl SemanticColors {
    /// Whether no state color is set (the section is then not written).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        [
            Semantic::Dim,
            Semantic::Error,
            Semantic::Warning,
            Semantic::Info,
            Semantic::Hint,
            Semantic::Added,
            Semantic::Modified,
            Semantic::Deleted,
            Semantic::Renamed,
            Semantic::Conflicted,
        ]
        .into_iter()
        .all(|s| self.get(s).is_none())
    }
}

impl CustomTheme {
    /// The colors and font attributes for `region`. The editor lives in its own
    /// [`EditorColors`] struct (it also carries the cursor), so it is projected
    /// into a [`RegionColors`] here to give all regions one shape.
    fn region_colors(&self, region: Region) -> RegionColors {
        match region {
            Region::MenuBar => self.menu_bar.clone(),
            Region::StatusBar => self.status_bar.clone(),
            Region::LeftDock => self.left_dock.clone(),
            Region::RightDock => self.right_dock.clone(),
            Region::Editor => RegionColors {
                foreground: self.editor.foreground,
                background: self.editor.background,
                font_style: self.editor.font_style.clone(),
                font_weight: self.editor.font_weight.clone(),
            },
        }
    }
}

impl RegionColors {
    /// Font attributes (`ITALIC` / `BOLD`) requested by this region, if any.
    fn modifiers(&self) -> Modifier {
        let mut m = Modifier::empty();
        if self.font_style.as_deref() == Some("italic") {
            m |= Modifier::ITALIC;
        }
        if self.font_weight.as_deref() == Some("bold") {
            m |= Modifier::BOLD;
        }
        m
    }
}

/// The active theme. Always `Some` after the host applies one at startup; the
/// fallbacks above cover the brief window before that. Accessed only through
/// `read`/`write` so a poisoned lock is recovered rather than panicking.
static CUSTOM: RwLock<Option<CustomTheme>> = RwLock::new(None);

/// Set (or clear) the active theme.
pub fn set_custom(theme: Option<CustomTheme>) {
    *write() = theme;
}

/// Name of the active theme, if one is active.
#[must_use]
pub fn custom_name() -> Option<String> {
    read().as_ref().map(|c| c.name.clone())
}

/// Convert a theme `[R, G, B]` triple into a ratatui truecolor.
fn rgb(c: Rgb) -> Color {
    Color::Rgb(c[0], c[1], c[2])
}

/// Foreground color for `region`: the theme's, or the primary editor foreground.
#[must_use]
pub fn region_fg(region: Region) -> Color {
    if let Some(ct) = read().as_ref()
        && let Some(c) = ct.region_colors(region).foreground
    {
        return rgb(c);
    }
    fg()
}

/// Background color for `region`: the theme's, or the primary editor background.
#[must_use]
pub fn region_bg(region: Region) -> Color {
    if let Some(ct) = read().as_ref()
        && let Some(c) = ct.region_colors(region).background
    {
        return rgb(c);
    }
    bg()
}

/// Font attributes (`ITALIC` / `BOLD`) the active theme requests for `region`.
#[must_use]
pub fn region_modifiers(region: Region) -> Modifier {
    read()
        .as_ref()
        .map_or_else(Modifier::empty, |ct| ct.region_colors(region).modifiers())
}

/// Base style (fg on bg, plus any custom font attributes) for `region`.
#[must_use]
pub fn region_base(region: Region) -> Style {
    Style::default()
        .fg(region_fg(region))
        .bg(region_bg(region))
        .add_modifier(region_modifiers(region))
}

/// Cursor color from the active theme, if one specifies it.
#[must_use]
pub fn editor_cursor() -> Option<Color> {
    read().as_ref().and_then(|c| c.editor.cursor).map(rgb)
}

/// Syntax-highlight colors as `(token, "#rrggbb")` pairs from the active theme.
/// Empty when the theme specifies no token colors (so the editor stays plain).
/// A theme's [`Semantic::Dim`] color also comes through as `org.markup` (Org
/// emphasis markers, link brackets, keywords): the editor then draws that markup
/// in the theme's own dim color instead of the terminal's dim attribute, whose
/// contrast no theme controls (spec/accessibility).
#[must_use]
pub fn syntax_theme() -> Vec<(&'static str, String)> {
    let guard = read();
    let Some(ct) = guard.as_ref() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (token, color) in [
        ("keyword", ct.syntax.keyword),
        ("string", ct.syntax.string),
        ("comment", ct.syntax.comment),
        ("number", ct.syntax.number),
    ] {
        if let Some([r, g, b]) = color {
            out.push((token, format!("#{r:02x}{g:02x}{b:02x}")));
        }
    }
    if let Some([r, g, b]) = ct.semantic.dim {
        out.push(("org.markup", format!("#{r:02x}{g:02x}{b:02x}")));
    }
    out
}

/// The active theme's color for one syntax token (`"keyword"`, `"string"`,
/// `"comment"`, `"number"`); `None` when no theme is active, the token is
/// unknown, or the theme leaves it unset.
#[must_use]
pub fn syntax_color(token: &str) -> Option<Color> {
    let guard = read();
    let ct = guard.as_ref()?;
    let color = match token {
        "keyword" => ct.syntax.keyword,
        "string" => ct.syntax.string,
        "comment" => ct.syntax.comment,
        "number" => ct.syntax.number,
        _ => None,
    }?;
    Some(rgb(color))
}

/// Parse a single theme from JSON, returning `None` if it doesn't parse.
#[must_use]
pub fn parse_theme(json: &str) -> Option<CustomTheme> {
    serde_json::from_str(json).ok()
}

/// Serialize `theme` back to the same JSON shape [`parse_theme`] reads
/// (T202's theme editor Save As). Pretty-printed so a saved file is easy to
/// hand-edit afterward, matching every bundled theme's own formatting.
///
/// # Errors
/// The `serde_json` error if the theme cannot be serialized. [`CustomTheme`]
/// contains no type `serde_json` cannot represent (no floats, no non-string map
/// keys), so this does not happen for a real theme; it is an error, never an
/// empty file saved as if it were the theme.
pub fn to_json(theme: &CustomTheme) -> Result<String, serde_json::Error> {
    serde_json::to_string_pretty(theme)
}

/// Load all themes (`*.json`) from `dir`, sorted by name. Unreadable or malformed
/// files are skipped.
#[must_use]
pub fn load_custom_themes(dir: &Path) -> Vec<CustomTheme> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for entry in rd.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            if let Ok(text) = std::fs::read_to_string(&path)
                && let Some(theme) = parse_theme(&text)
            {
                out.push(theme);
            }
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Apply `theme` as the active theme.
pub fn apply(theme: &CustomTheme) {
    set_custom(Some(theme.clone()));
}

/// The display names for a list of `themes`, for the View → Theme submenu:
/// de-duplicated by name (case-insensitively; the first of any repeated name
/// wins, so user-installed themes shadow bundled ones) and sorted by name.
#[must_use]
pub fn theme_names(themes: &[CustomTheme]) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    let mut names: Vec<String> = Vec::new();
    for theme in themes {
        let key = theme.name.to_lowercase();
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        names.push(theme.name.clone());
    }
    names.sort_by_key(|n| n.to_lowercase());
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contrast_ratios_match_the_wcag_reference_values() {
        assert!((contrast_ratio([0, 0, 0], [255, 255, 255]) - 21.0).abs() < 1e-9);
        assert!((contrast_ratio([255, 255, 255], [0, 0, 0]) - 21.0).abs() < 1e-9);
        assert!((contrast_ratio([9, 9, 9], [9, 9, 9]) - 1.0).abs() < 1e-9);
        // #767676 on white: the well-known 4.54:1 AA threshold gray.
        assert!((contrast_ratio([118, 118, 118], [255, 255, 255]) - 4.54).abs() < 0.01);
    }

    #[test]
    fn semantic_colors_round_trip_and_skip_when_empty() {
        let t = theme(r#"{ "name": "x", "semantic": { "added": [1, 2, 3] } }"#);
        assert_eq!(t.semantic.get(Semantic::Added), Some([1, 2, 3]));
        assert!(!t.semantic.is_empty());
        let json = to_json(&t).unwrap();
        assert!(json.contains("\"semantic\""), "{json}");
        let plain = to_json(&theme(r#"{ "name": "y" }"#)).unwrap();
        assert!(
            !plain.contains("semantic"),
            "an empty section is not written"
        );
    }

    fn theme(json: &str) -> CustomTheme {
        serde_json::from_str(json).unwrap()
    }

    // One test to keep the process-global theme state sequential.
    #[test]
    fn parsing_regions_and_names() {
        let t = theme(
            r#"{
                "name": "test",
                "menu-bar": { "foreground": [1, 2, 3], "background": [4, 5, 6] },
                "editor": { "foreground": [7, 8, 9], "background": [10, 11, 12] }
            }"#,
        );
        assert_eq!(t.name, "test");

        set_custom(Some(t));
        assert_eq!(region_fg(Region::MenuBar), Color::Rgb(1, 2, 3));
        assert_eq!(region_bg(Region::MenuBar), Color::Rgb(4, 5, 6));
        assert_eq!(region_fg(Region::Editor), Color::Rgb(7, 8, 9));
        // An unspecified region channel falls back to the primary editor color.
        assert_eq!(region_bg(Region::LeftDock), Color::Rgb(10, 11, 12));
        assert_eq!(custom_name().as_deref(), Some("test"));

        // theme_names de-dups (case-insensitively) and sorts by name.
        let names = theme_names(&[
            theme(r#"{ "name": "Nord" }"#),
            theme(r#"{ "name": "Dark" }"#),
            theme(r#"{ "name": "dark" }"#), // duplicate of "Dark"
        ]);
        assert_eq!(names, vec!["Dark".to_string(), "Nord".to_string()]);

        // Applying a theme makes it active.
        apply(&theme(
            r#"{ "name": "Light", "editor": { "foreground": [40, 40, 40] } }"#,
        ));
        assert_eq!(custom_name().as_deref(), Some("Light"));
        assert_eq!(fg(), Color::Rgb(40, 40, 40));

        // Syntax colors: set tokens resolve, unset and unknown ones are None.
        apply(&theme(
            r#"{
                "name": "Syn",
                "syntax": { "keyword": [1, 1, 1], "string": [2, 2, 2], "number": [4, 4, 4] }
            }"#,
        ));
        assert_eq!(syntax_color("keyword"), Some(Color::Rgb(1, 1, 1)));
        assert_eq!(syntax_color("number"), Some(Color::Rgb(4, 4, 4)));
        assert_eq!(syntax_color("comment"), None, "unset token");
        assert_eq!(syntax_color("nonsense"), None, "unknown token");
        // And the editor-facing pairs include the number token.
        let pairs = syntax_theme();
        assert!(
            !pairs.iter().any(|(t, _)| *t == "org.markup"),
            "no dim color, no org.markup override: {pairs:?}"
        );
        assert!(
            pairs.contains(&("number", "#040404".to_string())),
            "{pairs:?}"
        );

        // State colors: unset ones are None, and with no `dim` the dim
        // styles use the terminal's dim attribute...
        assert_eq!(semantic(Semantic::Error), None);
        assert!(dim().add_modifier.contains(Modifier::DIM));
        assert!(title(false).add_modifier.contains(Modifier::DIM));
        // ...while a theme's own `dim` color replaces the attribute, so its
        // contrast is the theme's to set (spec/accessibility).
        apply(&theme(
            r#"{
                "name": "HC",
                "editor": { "foreground": [255, 255, 255] },
                "semantic": { "dim": [190, 190, 190], "error": [255, 102, 102] }
            }"#,
        ));
        assert_eq!(semantic(Semantic::Error), Some(Color::Rgb(255, 102, 102)));
        assert_eq!(semantic(Semantic::Hint), None, "unset state");
        // Org markup takes the theme's dim color too (no syntax colors needed).
        assert_eq!(
            syntax_theme(),
            vec![("org.markup", "#bebebe".to_string())],
            "a theme's dim color reaches the editor as org.markup"
        );
        for style in [dim(), title(false), region_title(Region::StatusBar, false)] {
            assert_eq!(style.fg, Some(Color::Rgb(190, 190, 190)));
            assert!(!style.add_modifier.contains(Modifier::DIM), "{style:?}");
        }
        assert_eq!(title(true).fg, Some(Color::Rgb(255, 255, 255)));

        // T534 (Run H): a panic while another thread holds the lock must not
        // poison it for good — before the fix (a bare `.expect("theme
        // lock")`), every call below would itself panic once poisoned. Stays
        // in this same test (not a separate one) per the file's own "one
        // test to keep the process-global theme state sequential" rule above.
        let panicked = std::thread::spawn(|| {
            let _guard = CUSTOM.write().unwrap();
            panic!("simulated panic while holding the theme lock");
        })
        .join();
        assert!(panicked.is_err(), "the spawned thread did panic");
        let _ = fg(); // would panic here before the fix
        let _ = bg();
        set_custom(Some(theme(r#"{ "name": "after-poison" }"#)));
        assert_eq!(custom_name().as_deref(), Some("after-poison"));

        // `load_custom_themes` loads valid `.json`, skips non-json and invalid json,
        // and sorts by name; `apply` installs one as active.
        let dir = std::env::temp_dir().join(format!("vix-theme-load-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        std::fs::write(dir.join("notes.txt"), "not a theme").unwrap();
        std::fs::write(dir.join("broken.json"), "{ invalid").unwrap();
        std::fs::write(dir.join("z.json"), r#"{ "name": "Zulu" }"#).unwrap();
        std::fs::write(dir.join("a.json"), r#"{ "name": "Alpha" }"#).unwrap();
        let loaded = load_custom_themes(&dir);
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0].name, "Alpha");
        assert_eq!(loaded[1].name, "Zulu");
        apply(&loaded[0]);
        assert_eq!(custom_name().as_deref(), Some("Alpha"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

//! Nerd Font icons, plus a re-export of the [`vix_theme_model`] theme model.
//!
//! The JSON theme model and its ratatui styles live in the `vix-theme-model`
//! crate; this module re-exports them as `crate::*` and keeps the icon set
//! (which is not part of the theme model), and the color-depth fallback
//! ([`color_depth`]: detect how many colors the terminal shows, and
//! downsample RGB to 256 or 16 colors, T628).
//!
//! Callers throughout the workspace depend on `vix_theme::*` rather than on
//! `vix-theme-model` directly, so the split is invisible to them. Owning spec:
//! `crates/vix-theme/spec/index.md`.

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

pub mod color_depth;

pub use color_depth::{ColorDepth, TermEnv, downsample};
pub use vix_theme_model::{
    CustomTheme, Region, Semantic, SemanticColors, base, bg, contrast_ratio, custom_name, dim,
    editor_cursor, fg, region_base, region_bg, region_fg, region_modifiers, region_title, selected,
    semantic, set_custom, syntax_color, syntax_theme, title,
};

/// Nerd Font glyphs (monospace). They render best with a patched "Nerd Font"
/// and degrade to a placeholder box in fonts without the glyphs.
pub mod icon {
    /// Closed folder.
    pub const FOLDER: &str = "\u{f07b}";
    /// Open folder.
    pub const FOLDER_OPEN: &str = "\u{f07c}";
    /// Generic file.
    pub const FILE: &str = "\u{f15b}";
    /// Unsaved-buffer dot.
    pub const FILE_DIRTY: &str = "\u{f111}";
    /// Rust source file.
    pub const RUST: &str = "\u{e7a8}";
    /// Markdown file.
    pub const MARKDOWN: &str = "\u{f48a}";
    /// Calendar.
    pub const CALENDAR: &str = "\u{f073}";
    /// Clock.
    pub const CLOCK: &str = "\u{f017}";
    /// Magnifying glass (search).
    pub const SEARCH: &str = "\u{f002}";
    /// Bell (messages).
    pub const BELL: &str = "\u{f0f3}";
    /// Close / error mark.
    pub const CLOSE: &str = "\u{f00d}";
    /// Information mark.
    pub const INFO: &str = "\u{f05a}";
    /// Palette / app logo glyph.
    pub const PALETTE: &str = "\u{f120}";
    /// Table grid (ASCII panel).
    pub const TABLE: &str = "\u{f0ce}";
    /// Git branch (Powerline).
    pub const BRANCH: &str = "\u{e0a0}";
    /// Code / outline glyph.
    pub const CODE: &str = "\u{f121}";
    /// Symbolic link (Octicons `nf-oct-link`).
    pub const LINK: &str = "\u{f44c}";
    /// Bulleted list / outline (Font Awesome `nf-fa-list`).
    pub const LIST: &str = "\u{f03a}";
    /// Database cylinder (Font Awesome `nf-fa-database`).
    pub const DATABASE: &str = "\u{f1c0}";
}

/// Pick a file icon from a path's extension.
///
/// Only the text after the *last* `.` is considered and the match is
/// case-sensitive; unknown or missing extensions get the generic [`icon::FILE`].
///
/// # Examples
///
/// ```
/// use vix_theme::{file_icon, icon};
/// assert_eq!(file_icon("main.rs"), icon::RUST);
/// assert_eq!(file_icon("Makefile"), icon::FILE);
/// ```
#[must_use]
pub fn file_icon(name: &str) -> &'static str {
    // `rsplit` always yields at least one item; for a name with no dot the
    // whole name is "the extension" and simply matches nothing below.
    match name.rsplit('.').next().unwrap_or("") {
        "rs" => icon::RUST,
        "md" | "markdown" => icon::MARKDOWN,
        _ => icon::FILE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_icon_matches_known_extensions() {
        assert_eq!(file_icon("main.rs"), icon::RUST);
        assert_eq!(file_icon("README.md"), icon::MARKDOWN);
        assert_eq!(file_icon("notes.markdown"), icon::MARKDOWN);
    }

    #[test]
    fn file_icon_falls_back_to_generic_file() {
        assert_eq!(file_icon("Cargo.toml"), icon::FILE, "unknown extension");
        assert_eq!(file_icon("Makefile"), icon::FILE, "no extension at all");
        assert_eq!(file_icon(""), icon::FILE, "empty name");
    }

    #[test]
    fn file_icon_extension_match_is_case_sensitive() {
        // Not necessarily desirable, but this documents current behavior so a
        // future change to case-fold extensions is a deliberate decision, not
        // an accidental regression this test would otherwise miss.
        assert_eq!(file_icon("main.RS"), icon::FILE);
    }

    #[test]
    fn file_icon_uses_the_last_extension_of_a_multi_dot_name() {
        assert_eq!(file_icon("archive.tar.rs"), icon::RUST);
    }
}

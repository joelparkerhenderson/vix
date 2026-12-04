//! Theme loading (T828): read every bundled theme with
//! `theme_model::load_custom_themes`, list the names the View → Theme
//! submenu shows, make one active with `theme_model::apply`, and read the
//! colors every render path reads from it, checking text contrast.
//! (`theme_roundtrip` shows saving a custom theme.)
//!
//! Self-checking: it panics if a bundled theme does not load, if the
//! active theme's colors are not the ones its JSON file holds, or if its
//! text falls below 4.5:1 contrast.
//!
//! Run with: `cargo run --example theme_catalog`
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]
#![warn(clippy::pedantic)]

use std::path::Path;

use ratatui::style::Color;
use vix::theme_model::{self, contrast_ratio};

fn main() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("themes");
    let bundled = std::fs::read_dir(&dir)
        .expect("read tui/themes")
        .filter(|e| {
            e.as_ref()
                .is_ok_and(|e| e.path().extension().is_some_and(|x| x == "json"))
        })
        .count();
    let themes = theme_model::load_custom_themes(&dir);
    assert_eq!(themes.len(), bundled, "every bundled theme parses");
    let names = theme_model::theme_names(&themes);
    println!("{} themes: {}", names.len(), names.join(", "));

    let nord = themes
        .iter()
        .find(|t| t.name == "Nord")
        .expect("Nord is bundled");
    theme_model::apply(nord);
    assert_eq!(theme_model::custom_name().as_deref(), Some("Nord"));

    let fg = nord.editor.foreground.expect("Nord sets a foreground");
    let bg = nord.editor.background.expect("Nord sets a background");
    assert_eq!(theme_model::fg(), Color::Rgb(fg[0], fg[1], fg[2]));
    assert_eq!(theme_model::bg(), Color::Rgb(bg[0], bg[1], bg[2]));
    if let Some(k) = nord.syntax.keyword {
        assert_eq!(
            theme_model::syntax_color("keyword"),
            Some(Color::Rgb(k[0], k[1], k[2]))
        );
    }
    let ratio = contrast_ratio(fg, bg);
    println!("Nord editor text {fg:?} on {bg:?}: contrast {ratio:.2}:1");
    assert!(ratio >= 4.5, "Nord text contrast {ratio:.2} is below 4.5:1");
    println!("syntax colors: {:?}", theme_model::syntax_theme());
    println!("ok: theme_catalog");
}

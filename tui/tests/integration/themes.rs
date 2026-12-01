//! Regression coverage for the bundled `themes/*.json` files (T203): pinned
//! color values so a slot can't silently drift, plus a name-uniqueness check
//! (which would have caught a real bug found while adding this: two files —
//! `phosphor-amber.json` and `safelight-red.json` — both declared
//! `"name": "Phosphor Amber"`, so the picker only ever offered one of the
//! two). `tests/snapshots.rs` covers each of these with a rendered-screen
//! smoke test; this file pins the actual RGB values `insta`'s plain-text
//! screen flattening can't see (it captures only glyphs, not color/style).

// Shared fixtures/helpers live in `common.rs`; this file needs `fs` from
// there, and a glob import earns its keep over a long explicit list.
#![allow(
    clippy::wildcard_imports,
    reason = "every test needs a handful of the shared helpers in common.rs"
)]

use crate::integration::common::*;

fn theme(json: &str) -> vix::theme_model::CustomTheme {
    vix::theme_model::parse_theme(json).expect("bundled theme JSON parses")
}

#[test]
fn solarized_dark_pins_its_documented_palette() {
    let t = theme(include_str!("../../themes/solarized-dark.json"));
    assert_eq!(t.name, "Solarized Dark");
    assert_eq!(t.editor.background, Some([0, 43, 54]));
    assert_eq!(t.editor.foreground, Some([131, 148, 150]));
    assert_eq!(t.syntax.keyword, Some([133, 153, 0]));
    assert_eq!(t.syntax.string, Some([42, 161, 152]));
}

#[test]
fn solarized_light_pins_its_documented_palette() {
    let t = theme(include_str!("../../themes/solarized-light.json"));
    assert_eq!(t.name, "Solarized Light");
    assert_eq!(t.editor.background, Some([253, 246, 227]));
    assert_eq!(t.editor.foreground, Some([101, 123, 131]));
}

#[test]
fn tokyo_night_pins_its_documented_palette() {
    let t = theme(include_str!("../../themes/tokyo-night.json"));
    assert_eq!(t.name, "Tokyo Night");
    assert_eq!(t.editor.background, Some([26, 27, 38]));
    assert_eq!(t.editor.foreground, Some([192, 202, 245]));
}

#[test]
fn catppuccin_mocha_pins_its_documented_palette() {
    let t = theme(include_str!("../../themes/catppuccin-mocha.json"));
    assert_eq!(t.name, "Catppuccin Mocha");
    // The published Catppuccin Mocha base/text/mauve/green/peach values.
    assert_eq!(t.editor.background, Some([30, 30, 46]));
    assert_eq!(t.editor.foreground, Some([205, 214, 244]));
    assert_eq!(t.syntax.keyword, Some([203, 166, 247]));
    assert_eq!(t.syntax.string, Some([166, 227, 161]));
    assert_eq!(t.syntax.number, Some([250, 179, 135]));
}

#[test]
fn high_contrast_meets_wcag_aa_for_every_text_color() {
    let t = theme(include_str!("../../themes/high-contrast.json"));
    assert_eq!(t.name, "High Contrast");
    let bg = t.editor.background.expect("background set");
    assert_eq!(bg, [0, 0, 0], "pure black, for maximum headroom");
    // WCAG AA requires a contrast ratio of at least 4.5:1 for normal text
    // (https://www.w3.org/TR/WCAG21/#contrast-minimum); every text color this
    // theme uses clears that with room to spare (all are 11:1 or better —
    // see the ratios noted below, computed with the standard relative-
    // luminance formula).
    let fg = t.editor.foreground.expect("foreground set");
    assert_eq!(fg, [255, 255, 255], "pure white: 21:1 against black");
    assert_eq!(
        t.syntax.keyword,
        Some([255, 255, 0]),
        "yellow: 19.6:1 against black"
    );
    assert_eq!(
        t.syntax.string,
        Some([0, 255, 0]),
        "green: 15.3:1 against black"
    );
    assert_eq!(
        t.syntax.comment,
        Some([190, 190, 190]),
        "light gray: 11.3:1 against black — comments stay readable too"
    );
    assert_eq!(
        t.syntax.number,
        Some([0, 255, 255]),
        "cyan: 16.75:1 against black"
    );
}

/// WCAG 2.1 contrast ratio between two colors, from 1.0 to 21.0 (the
/// library's own, which the theme editor and these checks share).
fn contrast_ratio(a: [u8; 3], b: [u8; 3]) -> f64 {
    vix::theme_model::contrast_ratio(a, b)
}

/// Every slot of `t` that falls below WCAG AA: 4.5:1 for text (each region's
/// foreground on its background, each syntax color on the editor
/// background), 3:1 for the cursor.
fn wcag_aa_failures(t: &vix::theme_model::CustomTheme) -> Vec<String> {
    let mut failures = Vec::new();
    let mut check = |slot: &str, fg: Option<[u8; 3]>, bg: Option<[u8; 3]>, min: f64| {
        let (Some(fg), Some(bg)) = (fg, bg) else {
            failures.push(format!("{slot}: color not set"));
            return;
        };
        let ratio = contrast_ratio(fg, bg);
        if ratio < min {
            failures.push(format!(
                "{slot}: {fg:?} on {bg:?} is {ratio:.2}:1, needs {min}:1"
            ));
        }
    };
    for (slot, region) in [
        ("menu-bar", &t.menu_bar),
        ("status-bar", &t.status_bar),
        ("left-dock", &t.left_dock),
        ("right-dock", &t.right_dock),
    ] {
        check(slot, region.foreground, region.background, 4.5);
    }
    let bg = t.editor.background;
    check("editor", t.editor.foreground, bg, 4.5);
    check("syntax.keyword", t.syntax.keyword, bg, 4.5);
    check("syntax.string", t.syntax.string, bg, 4.5);
    check("syntax.comment", t.syntax.comment, bg, 4.5);
    check("syntax.number", t.syntax.number, bg, 4.5);
    check("editor.cursor", t.editor.cursor, bg, 3.0);
    failures
}

/// Every color pair the High Contrast theme draws that is under WCAG AAA's
/// 7:1 (`spec/accessibility`): each region's text on its background, each
/// syntax and state color on the editor background and on every region
/// background, and the glyph under the cursor (drawn in the editor
/// background color) on the cursor color.
fn wcag_aaa_failures(t: &vix::theme_model::CustomTheme) -> Vec<String> {
    use vix::theme_model::Semantic;
    let mut failures = Vec::new();
    let regions = [
        ("menu-bar", &t.menu_bar),
        ("status-bar", &t.status_bar),
        ("left-dock", &t.left_dock),
        ("right-dock", &t.right_dock),
    ];
    let mut backgrounds = vec![("editor", t.editor.background)];
    backgrounds.extend(regions.iter().map(|(slot, r)| (*slot, r.background)));
    let mut check = |slot: String, fg: Option<[u8; 3]>, bg: Option<[u8; 3]>| {
        let (Some(fg), Some(bg)) = (fg, bg) else {
            failures.push(format!("{slot}: color not set"));
            return;
        };
        let ratio = contrast_ratio(fg, bg);
        if ratio < 7.0 {
            failures.push(format!("{slot}: {fg:?} on {bg:?} is {ratio:.2}:1"));
        }
    };
    for (slot, region) in regions {
        check(slot.to_string(), region.foreground, region.background);
    }
    check("editor".into(), t.editor.foreground, t.editor.background);
    check("editor.cursor".into(), t.editor.background, t.editor.cursor);
    let syntax = [
        ("syntax.keyword", t.syntax.keyword),
        ("syntax.string", t.syntax.string),
        ("syntax.comment", t.syntax.comment),
        ("syntax.number", t.syntax.number),
    ];
    let states = [
        ("dim", Semantic::Dim),
        ("error", Semantic::Error),
        ("warning", Semantic::Warning),
        ("info", Semantic::Info),
        ("hint", Semantic::Hint),
        ("added", Semantic::Added),
        ("modified", Semantic::Modified),
        ("deleted", Semantic::Deleted),
        ("renamed", Semantic::Renamed),
        ("conflicted", Semantic::Conflicted),
    ];
    for (bg_slot, bg) in &backgrounds {
        for (slot, color) in syntax {
            check(format!("{slot} on {bg_slot}"), color, *bg);
        }
        for (name, state) in states {
            check(
                format!("semantic.{name} on {bg_slot}"),
                t.semantic.get(state),
                *bg,
            );
        }
    }
    failures
}

#[test]
fn high_contrast_meets_wcag_aaa_for_every_pair_it_draws() {
    let t = theme(include_str!("../../themes/high-contrast.json"));
    assert_eq!(wcag_aaa_failures(&t), Vec::<String>::new());
    // The checker does catch a failing pair (and an unset state color).
    let mut weak = t;
    weak.semantic.error = Some([205, 0, 0]);
    weak.semantic.hint = None;
    let failures = wcag_aaa_failures(&weak);
    assert!(
        failures
            .iter()
            .any(|f| f.starts_with("semantic.error on editor")),
        "{failures:?}"
    );
    assert!(
        failures.iter().any(|f| f.starts_with("semantic.hint")),
        "{failures:?}"
    );
}

#[test]
fn contrast_ratio_matches_the_wcag_reference_values() {
    assert!((contrast_ratio([0, 0, 0], [255, 255, 255]) - 21.0).abs() < 1e-9);
    assert!((contrast_ratio([128, 128, 128], [128, 128, 128]) - 1.0).abs() < 1e-9);
    // #767676 on white is the well-known 4.54:1 AA threshold gray.
    assert!((contrast_ratio([118, 118, 118], [255, 255, 255]) - 4.54).abs() < 0.01);
}

#[test]
fn dark_and_light_meet_wcag_aa() {
    for (file, json) in [
        ("dark.json", include_str!("../../themes/dark.json")),
        ("light.json", include_str!("../../themes/light.json")),
    ] {
        let failures = wcag_aa_failures(&theme(json));
        assert_eq!(failures, Vec::<String>::new(), "{file} fails WCAG AA");
    }
}

#[test]
fn a_low_contrast_user_theme_still_loads() {
    // Only Dark and Light are held to WCAG AA; a theme the user chooses is
    // loaded as written, whatever its contrast (crates/vix-theme/spec).
    let t = theme(
        r#"{ "name": "Fog", "editor": { "foreground": [120, 120, 120], "background": [110, 110, 110] } }"#,
    );
    assert_eq!(t.name, "Fog");
    assert_eq!(t.editor.foreground, Some([120, 120, 120]));
    assert_ne!(wcag_aa_failures(&t), Vec::<String>::new());
}

#[test]
fn bundled_theme_names_are_unique() {
    // Every `themes/*.json` file, parsed the same way the app embeds them
    // (crate::app::bundled_themes isn't public, so this walks the directory
    // directly — same files, same parser).
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/themes");
    let mut names: Vec<String> = fs::read_dir(dir)
        .expect("themes/ exists")
        .filter_map(Result::ok)
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| fs::read_to_string(e.path()).ok())
        .filter_map(|json| vix::theme_model::parse_theme(&json))
        .map(|t| t.name)
        .collect();
    names.sort();
    let mut deduped = names.clone();
    deduped.dedup();
    assert_eq!(
        names, deduped,
        "two bundled theme files declare the same name — the picker would \
         only ever offer one of them"
    );
}

// ----- Theme editor (T202) -------------------------------------------------
//
// Driven through `run_action`/`on_key` only, like every other overlay's own
// tests (see `keybinding_editor_*` in `tests/integration/keybindings.rs`) —
// `open_theme_editor`/`theme_editor_key`/`save_theme_as` are `pub(super)`,
// internal to the `app` module, not part of the public API these tests (a
// separate crate) can call directly.
//
// `save_theme_as`'s actual disk write goes through `Settings::themes_dir()`,
// which (like `Settings::keybindings_path()`, see T204's own tests) has no
// test-only override — these tests cover everything up to but not including
// a successful save, so none of them submits a non-empty name.

#[test]
fn open_theme_editor_starts_from_the_active_default_theme() {
    let _theme = live_theme_lock();
    let mut app = app_at(Path::new("."));
    assert_eq!(app.settings.theme, "dark", "the default");
    app.run_action("view.theme_edit");
    let editor = app.theme_editor.as_ref().expect("editor opened");
    // themes/dark.json's own documented values.
    assert_eq!(editor.theme.editor.foreground, Some([215, 215, 215]));
    assert_eq!(editor.theme.editor.background, Some([40, 40, 40]));
    assert_eq!(editor.selected, 0);
    assert!(!editor.dirty);
}

#[test]
fn theme_editor_navigation_moves_the_highlight() {
    let _theme = live_theme_lock();
    let mut app = app_at(Path::new("."));
    app.run_action("view.theme_edit");
    app.on_key(keycode(KeyCode::Down));
    assert_eq!(app.theme_editor.as_ref().unwrap().selected, 1);
    app.on_key(keycode(KeyCode::Up));
    assert_eq!(app.theme_editor.as_ref().unwrap().selected, 0);
}

#[test]
fn enter_opens_the_x11_picker_over_the_theme_editor() {
    let _theme = live_theme_lock();
    let mut app = app_at(Path::new("."));
    app.run_action("view.theme_edit");
    app.on_key(keycode(KeyCode::Enter));
    assert!(app.x11_panel.is_some(), "picker opened");
    assert!(
        app.theme_editor.is_some(),
        "editor stays open underneath the picker"
    );
}

#[test]
fn picking_a_color_applies_it_to_the_selected_slot_and_returns_to_the_editor() {
    let _theme = live_theme_lock();
    let mut app = app_at(Path::new("."));
    app.run_action("view.theme_edit");
    app.on_key(keycode(KeyCode::Enter)); // open the picker
    assert!(app.x11_panel.is_some());
    // Pick whatever the picker's own default selection is - this is about
    // the theme editor's slot actually changing, not which color it is.
    let picked = {
        let c = app.x11_panel.as_ref().unwrap().selected_color().unwrap();
        [c.r, c.g, c.b]
    };
    app.on_key(keycode(KeyCode::Enter)); // choose it (routes to x11_key)
    assert!(
        app.x11_panel.is_none(),
        "the picker closes once a color is chosen"
    );
    let editor = app.theme_editor.as_ref().expect("back at the editor");
    assert_eq!(
        editor.theme.menu_bar.foreground,
        Some(picked),
        "the highlighted slot (row 0: Menu Bar Foreground) now holds the picked color"
    );
    assert!(editor.dirty);
}

#[test]
fn esc_closes_the_theme_editor_and_reverts_the_live_preview() {
    let _theme = live_theme_lock();
    let mut app = app_at(Path::new("."));
    app.run_action("view.theme_edit");
    // Edit a slot (via the same real picker flow the UI uses) so the live
    // preview genuinely differs from the committed theme, then cancel.
    app.on_key(keycode(KeyCode::Enter));
    app.on_key(keycode(KeyCode::Enter));
    assert!(app.theme_editor.as_ref().unwrap().dirty, "an edit was made");
    app.on_key(esc());
    assert!(app.theme_editor.is_none());
    assert_eq!(
        app.settings.theme, "dark",
        "cancelling never touches the committed setting"
    );
    // The live-active theme model reverted too, not just the closed panel's
    // own draft - Dark's real menu-bar foreground, [215, 215, 215].
    assert_eq!(
        vix::theme::region_fg(vix::theme::Region::MenuBar),
        ratatui::style::Color::Rgb(215, 215, 215)
    );
}

#[test]
fn ctrl_s_opens_the_save_as_prompt() {
    let _theme = live_theme_lock();
    let mut app = app_at(Path::new("."));
    app.run_action("view.theme_edit");
    app.on_key(ctrl('s'));
    let prompt = app.prompt.as_ref().expect("save-as prompt open");
    assert!(matches!(prompt.kind, vix::app::PromptKind::ThemeSaveAs));
}

#[test]
fn save_theme_as_with_an_empty_name_is_a_no_op() {
    let _theme = live_theme_lock();
    // Submitting the prompt empty never reaches `Settings::themes_dir()`
    // (checked first, before any disk access), so this is safe to run for
    // real rather than needing a test-only override.
    let mut app = app_at(Path::new("."));
    app.run_action("view.theme_edit");
    app.on_key(ctrl('s'));
    app.on_key(keycode(KeyCode::Enter)); // submit the empty prompt
    assert!(
        app.theme_editor.is_some(),
        "an empty name leaves the editor open, nothing saved"
    );
}

/// The four `… Monochrome` themes are each all one color:
/// every region's foreground is that color on black, there are no syntax
/// colors, and no cursor color, so the cursor is a reversed block of that
/// color (`crates/vix-theme/spec/index.md`, "Single-color themes").
#[test]
fn single_color_themes_use_one_color_only() {
    for (json, name, color) in [
        (
            include_str!("../../themes/phosphor-green-monochrome.json"),
            "Phosphor Green Monochrome",
            [65, 255, 0],
        ),
        (
            include_str!("../../themes/phosphor-amber-monochrome.json"),
            "Phosphor Amber Monochrome",
            [255, 191, 0],
        ),
        (
            include_str!("../../themes/phosphor-white-monochrome.json"),
            "Phosphor White Monochrome",
            [230, 230, 215],
        ),
        (
            include_str!("../../themes/safelight-red-monochrome.json"),
            "Safelight Red Monochrome",
            [255, 0, 0],
        ),
    ] {
        let t = theme(json);
        assert_eq!(t.name, name);
        let regions = [
            (t.menu_bar.foreground, t.menu_bar.background),
            (t.status_bar.foreground, t.status_bar.background),
            (t.left_dock.foreground, t.left_dock.background),
            (t.right_dock.foreground, t.right_dock.background),
            (t.editor.foreground, t.editor.background),
        ];
        for (fg, bg) in regions {
            assert_eq!(fg, Some(color), "{name}: one foreground");
            assert_eq!(bg, Some([0, 0, 0]), "{name}: black background");
        }
        let s = &t.syntax;
        assert_eq!(
            (s.keyword, s.string, s.comment, s.number),
            (None, None, None, None),
            "{name}: no syntax colors"
        );
        assert_eq!(t.editor.cursor, None, "{name}: reverse-video cursor");
        assert_eq!(
            t.single_color(),
            Some((color, [0, 0, 0])),
            "{name}: single-color"
        );
    }
}

/// A real frame with colors drawn outside the theme (the compare gutter's
/// yellow, green and red marks) comes out all one color after the
/// single-color repaint. The repaint is applied to the buffer directly rather
/// than by switching the process-wide theme, which would race other tests.
#[test]
fn single_color_repaint_leaves_only_the_theme_color() {
    use ratatui::style::Color;
    use ratatui::{Terminal, backend::TestBackend};
    let dir = unique_dir("single-color-frame");
    fs::write(dir.join("old.txt"), "a\nb\nc\n").unwrap();
    fs::write(dir.join("new.txt"), "a\nB\nc\nd\n").unwrap();
    let mut app = app_at(&dir);
    app.open_compare_files(&dir.join("old.txt"), &dir.join("new.txt"));
    let mut term = Terminal::new(TestBackend::new(100, 24)).unwrap();
    term.draw(|f| vix::ui::draw(&mut app, f)).unwrap();
    let mut buf = term.backend().buffer().clone();
    let colors = |b: &ratatui::buffer::Buffer| {
        let mut seen: Vec<Color> = b.content.iter().flat_map(|c| [c.fg, c.bg]).collect();
        seen.sort_by_key(|c| format!("{c:?}"));
        seen.dedup();
        seen
    };
    assert!(
        colors(&buf).len() > 2,
        "the frame starts out in several colors"
    );
    let green = Color::Rgb(65, 255, 0);
    let black = Color::Rgb(0, 0, 0);
    vix::theme_model::single_color::flatten(&mut buf, green, black);
    for c in colors(&buf) {
        assert!(
            c == green || c == black,
            "only the theme color is left: {c:?}"
        );
    }
    fs::remove_dir_all(&dir).ok();
}

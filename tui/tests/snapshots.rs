//! TUI snapshot tests (`spec/test/index.md`'s "Snapshot" layer).
//!
//! Each test boots a real [`vix::app::App`], drives it with scripted key
//! events exactly like `tests/integration.rs` does, renders one frame to a
//! ratatui [`TestBackend`] at a fixed size, flattens that frame to plain
//! text, and compares it against a golden file under `tests/snapshots/`
//! with `insta::assert_snapshot!`.
//!
//! Screens are rendered at 100×30 unless a scenario needs a different size.
//! The locale is pinned to `en` in every test (`rust_i18n::locale()` is
//! process-global) so a screen's snapshot never depends on run order or on
//! another test file's locale changes elsewhere in the suite.
//!
//! Each app opens a small synthetic fixture tree, not the real repo root —
//! the repo checkout carries local-only, untracked top-level entries (build
//! output, downloaded dictionaries, …) that differ between a workstation and
//! a fresh CI checkout, which would make the explorer pane's contents (and
//! so the golden screen) depend on where the test runs.
//!
//! See "Reviewing/updating snapshots" in `agents/conventions.md` for the
//! workflow when a golden file needs to change.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]
// Default-feature only: the menu bar and palette differ in a build with a capability
// compiled out (T587).
#![cfg(feature = "full")]

use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

use ratatui::{Terminal, backend::TestBackend};
use vix_input::{KeyCode, KeyEvent, KeyModifiers};

use vix::app::App;
use vix::settings::Settings;

fn key(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)
}

fn func(n: u8) -> KeyEvent {
    KeyEvent::new(KeyCode::F(n), KeyModifiers::NONE)
}

fn alt(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::ALT)
}

fn type_str(app: &mut App, s: &str) {
    for c in s.chars() {
        if c == '\n' {
            app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        } else {
            app.on_key(key(c));
        }
    }
}

/// A small, fixed project tree under a fresh temp directory keyed by `tag`
/// and the process id, so parallel tests never collide and nothing here
/// depends on the machine running the test.
///
/// Rooted under `/tmp` rather than `vix_fileops::user_dirs::temp_dir()` deliberately: a
/// scenario that opens a real file shows its full canonicalized path in the
/// status bar (`Tab::path` is always `path.canonicalize()`d — see
/// `Editor::open` in `crates/vix-editor/src/editor.rs`), and `render_screen`
/// redacts that whole path back out to `<root>` — but only if it survives
/// intact. `vix_fileops::user_dirs::temp_dir()` resolves (via `TMPDIR`) to a long,
/// per-session path on macOS (`/var/folders/<hash>/T/`, itself a symlink
/// `canonicalize()` resolves to `/private/var/folders/...`) that the status
/// bar's limited width truncates before the redaction ever sees the whole
/// string, leaving a machine- and run-specific fragment in the golden file.
/// `/tmp` canonicalizes to something short on both Linux (`/tmp`) and macOS
/// (`/private/tmp`) — short enough that the full path fits and gets redacted
/// cleanly. (Unix-only, matching this suite's `ubuntu-latest`/`macos-latest`
/// CI matrix — no `windows-latest` job to keep portable for.)
fn fixture_root(tag: &str) -> PathBuf {
    let dir = PathBuf::from("/tmp").join(format!("vix-snapshot-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(dir.join("Cargo.toml"), "[package]\nname = \"demo\"\n").unwrap();
    fs::write(dir.join("README.md"), "# Demo\n").unwrap();
    fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
    dir
}

/// A fixture tree (see [`fixture_root`]) turned into a git repo with one
/// commit, then given an unstaged change to `README.md` so `git.changes`
/// has something to show. The branch name is forced explicitly
/// (`git init -b`) rather than left to `init.defaultBranch`, which differs
/// by machine (`master` vs `main` vs a custom default) and would otherwise
/// leak into the golden screen's title bar.
fn git_fixture_root(tag: &str) -> PathBuf {
    let dir = fixture_root(tag);
    let git = |args: &[&str]| {
        let status = Command::new("git")
            .current_dir(&dir)
            .args(args)
            .status()
            .expect("git must be on PATH to build the fixture repo");
        assert!(status.success(), "git {args:?} failed");
    };
    git(&["init", "-b", "vix-test"]);
    git(&["config", "user.name", "vix-test"]);
    git(&["config", "user.email", "vix-test@example.invalid"]);
    // Belt-and-braces against a global `core.autocrlf`/`.gitattributes`
    // normalizing the freshly-written files into a spurious "modified".
    git(&["config", "core.autocrlf", "false"]);
    // Never inherit the real developer's `commit.gpgsign=true` (global
    // config) for this throwaway fixture repo — it would invoke their real
    // signing key just to build a test fixture, and could hang on a
    // passphrase prompt.
    git(&["config", "commit.gpgsign", "false"]);
    git(&["add", "-A"]);
    git(&["commit", "-m", "initial"]);
    fs::write(dir.join("README.md"), "# Demo\n\nUpdated.\n").unwrap();
    dir
}

/// Build an app with a realistic viewport, rooted at `root`.
fn app_at_root(root: PathBuf) -> App {
    rust_i18n::set_locale("en");
    let mut app = App::new(root, Settings::default());
    app.layout.editor = ratatui::layout::Rect::new(0, 0, 100, 30);
    app
}

/// Build an app rooted at a fresh fixture tree unique to `tag`.
fn app_at(tag: &str) -> App {
    app_at_root(fixture_root(tag))
}

/// Render one frame and flatten it to plain text: one line per row, each
/// trimmed of trailing spaces so an unrelated cell-width fix elsewhere in
/// the screen doesn't ripple through every row's diff.
///
/// Any row containing the fixture root's absolute path (raw or
/// canonicalized — e.g. macOS resolves `/var` to `/private/var`) is
/// replaced wholesale with a fixed placeholder line, not just had that
/// substring swapped out: the status bar shows the full path for a file
/// outside the workspace-relative case (and, for a freshly opened file,
/// shows it a *second* time inside the status message, `t!("status.opened",
/// path = ...)`), and that path bakes in both the temp directory's
/// OS-specific location and this process's id (the fixture is keyed by
/// it). A substring swap alone isn't enough — the status bar right-aligns
/// trailing fields (language, line ending, cursor position) against the
/// *real*, pre-redaction path length, so even a same-length replacement
/// token leaves a residue: a different amount of padding survives
/// depending on how long the real path happened to be, which still differs
/// by PID digit count alone (confirmed: this broke CI even after fixing
/// truncation — same OS as the machine that generated the golden file,
/// just a different-length PID). Blanking the whole row sidesteps that
/// layout dependency entirely instead of trying to out-think it.
fn render_screen(app: &mut App, width: u16, height: u16) -> String {
    let mut term = Terminal::new(TestBackend::new(width, height)).unwrap();
    term.draw(|f| vix::ui::draw(app, f)).unwrap();
    let buf = term.backend().buffer();
    let raw = app.root.display().to_string();
    let canonical =
        dunce::canonicalize(&app.root).map_or_else(|_| raw.clone(), |p| p.display().to_string());
    (0..height)
        .map(|y| {
            let line = (0..width)
                .map(|x| buf[(x, y)].symbol())
                .collect::<String>()
                .trim_end()
                .to_string();
            if line.contains(&canonical) || line.contains(&raw) {
                "<status bar redacted: shows the opened file's absolute path>".to_string()
            } else {
                line
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Symbols for the styles of [`render_styles`], in first-seen order.
const STYLE_SYMBOLS: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";

/// Render one frame and describe its colors and text attributes, which
/// [`render_screen`] drops (T831, "Visual regression" in `spec/test`): a
/// legend giving each distinct style (foreground, background, modifiers) a
/// symbol in the order it first appears, then the screen as a grid of those
/// symbols, one per cell, untrimmed (a space can still have a background).
/// Rows [`render_screen`] would redact are redacted here too.
fn render_styles(app: &mut App, width: u16, height: u16) -> String {
    let mut term = Terminal::new(TestBackend::new(width, height)).unwrap();
    term.draw(|f| vix::ui::draw(app, f)).unwrap();
    let buf = term.backend().buffer();
    let raw = app.root.display().to_string();
    let canonical =
        dunce::canonicalize(&app.root).map_or_else(|_| raw.clone(), |p| p.display().to_string());
    let mut legend: Vec<String> = Vec::new();
    let mut grid: Vec<String> = Vec::new();
    for y in 0..height {
        let text: String = (0..width).map(|x| buf[(x, y)].symbol()).collect();
        if text.contains(&canonical) || text.contains(&raw) {
            grid.push("<status bar redacted: shows the opened file's absolute path>".to_string());
            continue;
        }
        let row = (0..width)
            .map(|x| {
                let cell = &buf[(x, y)];
                let style = format!("fg {:?}  bg {:?}  {:?}", cell.fg, cell.bg, cell.modifier);
                let index = legend.iter().position(|s| *s == style).unwrap_or_else(|| {
                    legend.push(style);
                    legend.len() - 1
                });
                STYLE_SYMBOLS.chars().nth(index).unwrap_or_else(|| {
                    panic!("more than {} styles on one screen", STYLE_SYMBOLS.len())
                })
            })
            .collect();
        grid.push(row);
    }
    let mut out = String::new();
    for (style, symbol) in legend.iter().zip(STYLE_SYMBOLS.chars()) {
        let _ = writeln!(out, "{symbol}  {style}");
    }
    out.push('\n');
    out.push_str(&grid.join("\n"));
    out
}

#[test]
fn default_screen_with_no_file_open() {
    let mut app = app_at("default-screen");
    let screen = render_screen(&mut app, 100, 30);
    insta::assert_snapshot!(screen);
}

#[test]
fn editor_with_typed_rust_source() {
    let mut app = app_at("typed-rust-source");
    type_str(&mut app, "fn main() {\n    println!(\"hi\");\n}\n");
    let screen = render_screen(&mut app, 100, 30);
    insta::assert_snapshot!(screen);
}

#[test]
fn command_palette_open_with_a_query() {
    // `>` switches the palette to Commands mode, which ranks with
    // `palette::fuzzy_score` and ties-break on a stable catalog index — unlike
    // the default Files mode, which pushes matches in raw `ignore::WalkBuilder`
    // order (filesystem-traversal order, not sorted; see `build_file_index` in
    // `src/app.rs`) and so is not safe to pin in a golden screen.
    let mut app = app_at("command-palette");
    app.run_action("tools.palette");
    type_str(&mut app, ">goto");
    let screen = render_screen(&mut app, 100, 30);
    insta::assert_snapshot!(screen);
}

#[test]
fn welcome_screen() {
    let mut app = app_at("welcome");
    app.run_action("help.welcome");
    let screen = render_screen(&mut app, 100, 30);
    insta::assert_snapshot!(screen);
}

#[test]
fn editor_with_an_opened_rust_file() {
    let root = fixture_root("real-rust-file");
    fs::write(
        root.join("src/main.rs"),
        "struct Point {\n    x: i32,\n    y: i32,\n}\n\nfn main() {\n    let p = Point { x: 1, y: 2 };\n    println!(\"{p:?}\");\n}\n",
    )
    .unwrap();
    let mut app = app_at_root(root.clone());
    app.open_initial(&root.join("src/main.rs"));
    // Wide viewport: see the `render_screen` doc comment on why a scenario
    // that shows an opened file's path needs the whole thing to fit
    // unclipped.
    let screen = render_screen(&mut app, 220, 30);
    insta::assert_snapshot!(screen);
}

#[test]
fn file_menu_open() {
    // Alt+F is the File menu's mnemonic (`menu_index_for_alt` in `src/app.rs`).
    let mut app = app_at("file-menu");
    app.on_key(alt(KeyCode::Char('f')));
    let screen = render_screen(&mut app, 100, 30);
    insta::assert_snapshot!(screen);
}

#[test]
fn find_bar_with_matches() {
    let root = fixture_root("find-bar");
    fs::write(
        root.join("src/main.rs"),
        "fn main() {\n    let main_result = compute_main();\n    println!(\"{main_result}\");\n}\n",
    )
    .unwrap();
    let mut app = app_at_root(root.clone());
    app.open_initial(&root.join("src/main.rs"));
    app.run_action("edit.find");
    type_str(&mut app, "main");
    // Wide viewport — see the `render_screen` doc comment.
    let screen = render_screen(&mut app, 220, 30);
    insta::assert_snapshot!(screen);
}

#[test]
fn git_panel_with_changes() {
    let root = git_fixture_root("git-panel");
    let mut app = app_at_root(root);
    app.run_action("git.changes");
    let screen = render_screen(&mut app, 100, 30);
    insta::assert_snapshot!(screen);
}

#[test]
fn table_edit_surface() {
    let mut app = app_at("table-edit");
    type_str(&mut app, "name,role\nAda,Engineer\nGrace,Admiral\n");
    app.run_action("tools.edit_table");
    let screen = render_screen(&mut app, 100, 30);
    insta::assert_snapshot!(screen);
}

#[test]
fn f1_help_overlay() {
    let mut app = app_at("help-overlay");
    app.on_key(func(1));
    let screen = render_screen(&mut app, 100, 30);
    insta::assert_snapshot!(screen);
}

#[test]
fn zen_mode_hides_the_docks() {
    let mut app = app_at("zen-mode");
    type_str(&mut app, "fn main() {}\n");
    app.run_action("view.zen");
    let screen = render_screen(&mut app, 100, 30);
    insta::assert_snapshot!(screen);
}

#[test]
fn im_dock_with_notes_and_a_draft() {
    // T752: the IM dock beside the editor -- the conversation list (Notes),
    // the empty-conversation hint, the input line with a draft and the key
    // hint. No message is sent, so no clock time (which depends on the
    // machine's time zone) reaches the golden file.
    let mut app = app_at("im-dock");
    app.run_action("im.panel");
    type_str(&mut app, "see src/main.rs:1");
    let screen = render_screen(&mut app, 100, 30);
    insta::assert_snapshot!(screen);
}

#[test]
fn im_thread_marks_in_the_gutter() {
    // T753: an open thread (◆) on line 2 and a resolved one (◇) on line 4,
    // in the gutter-sign column next to the line numbers. Comments are
    // made through the menu actions and the prompt, as a user would; the
    // thread files land in the fixture's own `.vix/im/threads/`.
    let root = fixture_root("im-threads");
    fs::write(
        root.join("src/main.rs"),
        "fn main() {\n    let a = 1;\n    let b = 2;\n    println!(\"{a}{b}\");\n}\n",
    )
    .unwrap();
    let mut app = app_at_root(root.clone());
    app.open_initial(&root.join("src/main.rs"));
    let down = KeyEvent::new(KeyCode::Down, KeyModifiers::NONE);
    app.on_key(down);
    app.run_action("im.comment_line");
    type_str(&mut app, "why 1?\n");
    app.on_key(down);
    app.on_key(down);
    app.run_action("im.comment_line");
    type_str(&mut app, "fine\n");
    app.run_action("im.resolve_thread");
    let screen = render_screen(&mut app, 220, 30);
    insta::assert_snapshot!(screen);
}

#[test]
fn theme_other_than_default() {
    // A bundled theme name (from `themes/nord.json`), not one loaded from a
    // user's on-disk custom-themes directory — that keeps this deterministic
    // regardless of what the machine running the test happens to have there.
    let _theme = DefaultTheme::hold();
    let mut app = app_at("theme-nord");
    app.run_action("view.theme:Nord");
    let screen = render_screen(&mut app, 100, 30);
    insta::assert_snapshot!(screen);
}

#[test]
fn every_bundled_theme_renders_without_panicking() {
    // T203: a smoke test over *every* bundled `themes/*.json` file (not just
    // the five named ones `tests/integration/themes.rs` pins exact colors
    // for), so a malformed or incomplete theme JSON is caught regardless of
    // which theme it is — `insta`'s plain-text screen flattening can't tell
    // one theme's colors from another's (it captures only glyphs), so one
    // golden snapshot per theme would mostly duplicate `theme_other_than_
    // default` for no real coverage; actually applying each and rendering
    // it is what catches a `render` panic, the failure mode that matters
    // here.
    //
    // Read the files directly rather than going through `vix::menu::menus()`
    // (as `view_theme_submenu_lists_bundled_themes` does for just Dark/
    // Light): that menu is built once and cached process-wide, so which
    // themes its Theme submenu lists depends on test run order within this
    // binary — not a reliable way to enumerate "every bundled theme". The
    // `view.theme:<name>` action itself re-reads the bundled files fresh
    // each time regardless, so this doesn't need the menu at all.
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/themes");
    let names: Vec<String> = fs::read_dir(dir)
        .expect("themes/ exists")
        .filter_map(Result::ok)
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| fs::read_to_string(e.path()).ok())
        .filter_map(|json| vix::theme_model::parse_theme(&json))
        .map(|t| t.name)
        .collect();
    assert!(
        names.len() > 5,
        "expected at least the themes.rs-pinned five, got {}",
        names.len()
    );
    let _theme = DefaultTheme::hold();
    for name in names {
        let mut app = app_at("theme-smoke");
        app.run_action(&format!("view.theme:{name}"));
        let screen = render_screen(&mut app, 100, 30);
        assert!(!screen.trim().is_empty(), "{name} rendered a blank screen");
    }
}

// T831: visual regression. The text snapshots above cannot see a color; these
// pin the styles of a few screens that between them use most of the theme
// (syntax colors, the cursor line, the menu bar and a dropdown, the docks and
// the status bar), and the same editor screen downsampled to the 256- and
// 16-color palettes a terminal without truecolor gets.

/// The theme is process-wide (`vix::theme_model::set_custom`), so a test
/// that changes it would race a styles snapshot running beside it. Both hold
/// this lock; a styles test starts from the default theme and a theme test
/// puts the default back when it ends.
static THEME_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Hold [`THEME_LOCK`] with the default theme active, putting it back when
/// dropped.
struct DefaultTheme(
    #[allow(dead_code, reason = "held for its drop")] std::sync::MutexGuard<'static, ()>,
);

impl DefaultTheme {
    fn hold() -> Self {
        let guard = THEME_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        vix::theme_model::set_custom(None);
        DefaultTheme(guard)
    }
}

impl Drop for DefaultTheme {
    fn drop(&mut self) {
        vix::theme_model::set_custom(None);
    }
}

/// An opened, highlighted Rust file drawn at `depth`, as styles. Wide, so the
/// status bar's path is never clipped and its row is redacted whole (see
/// [`render_screen`]).
fn rust_file_styles(tag: &str, depth: vix::theme::color_depth::ColorDepth) -> String {
    let _theme = DefaultTheme::hold();
    let root = fixture_root(tag);
    fs::write(
        root.join("src/main.rs"),
        "// A point.\nstruct Point {\n    x: i32,\n}\n\nfn main() {\n    let p = Point { x: 1 };\n    println!(\"{}\", p.x);\n}\n",
    )
    .unwrap();
    let mut app = app_at_root(root.clone());
    app.terminal_caps.color_depth = depth;
    app.open_initial(&root.join("src/main.rs"));
    render_styles(&mut app, 220, 20)
}

#[test]
fn styles_editor_with_an_opened_rust_file() {
    let styles = rust_file_styles(
        "styles-rust",
        vix::theme::color_depth::ColorDepth::TrueColor,
    );
    insta::assert_snapshot!(styles);
}

#[test]
fn styles_editor_in_256_colors() {
    let styles = rust_file_styles(
        "styles-rust-256",
        vix::theme::color_depth::ColorDepth::Ansi256,
    );
    insta::assert_snapshot!(styles);
}

#[test]
fn styles_editor_in_16_colors() {
    let styles = rust_file_styles(
        "styles-rust-16",
        vix::theme::color_depth::ColorDepth::Ansi16,
    );
    insta::assert_snapshot!(styles);
}

#[test]
fn styles_file_menu_open() {
    let _theme = DefaultTheme::hold();
    let mut app = app_at("styles-file-menu");
    app.on_key(alt(KeyCode::Char('f')));
    let styles = render_styles(&mut app, 80, 24);
    insta::assert_snapshot!(styles);
}

#[test]
fn styles_theme_other_than_default() {
    let _theme = DefaultTheme::hold();
    // The active theme is one process-wide value, and every `App` another
    // test in this binary builds applies its saved theme (`Dark`) to it, so
    // Nord can be replaced between choosing it and drawing (1 run in 6 at
    // full parallelism). Only tests holding `THEME_LOCK` choose Nord, so a
    // frame with Nord in force before and after it was drawn in Nord.
    let nord = || vix::theme_model::custom_name().as_deref() == Some("Nord");
    let styles = (0..50)
        .find_map(|_| {
            let mut app = app_at("styles-theme-nord");
            app.run_action("view.theme:Nord");
            app.on_key(alt(KeyCode::Char('f')));
            let before = nord();
            let styles = render_styles(&mut app, 80, 24);
            (before && nord()).then_some(styles)
        })
        .expect("Nord stayed the theme for one whole frame in 50 tries");
    insta::assert_snapshot!(styles);
}

// T609: one snapshot per overlay family, driven by action id.

/// Open `action` over `typed` buffer text in a fresh fixture app and snapshot it.
fn overlay_screen(tag: &str, typed: &str, action: &str) -> String {
    let mut app = app_at(tag);
    if !typed.is_empty() {
        type_str(&mut app, typed);
    }
    app.run_action(action);
    render_screen(&mut app, 100, 30)
}

#[test]
fn calculator_overlay() {
    insta::assert_snapshot!(overlay_screen("ov-calc", "", "tools.calculator"));
}

#[test]
fn color_converter_overlay() {
    insta::assert_snapshot!(overlay_screen("ov-color", "", "tools.color_converter"));
}

#[test]
fn edit_json_surface() {
    insta::assert_snapshot!(overlay_screen(
        "ov-json",
        "{\"name\": \"vix\", \"tags\": [\"tui\", \"editor\"]}",
        "tools.edit_json",
    ));
}

#[test]
fn edit_yaml_surface() {
    insta::assert_snapshot!(overlay_screen(
        "ov-yaml",
        "name: vix\ntags:\n- tui\n- editor\n",
        "tools.edit_yaml",
    ));
}

#[test]
fn edit_bytes_surface() {
    insta::assert_snapshot!(overlay_screen(
        "ov-bytes",
        "Hello, Vix!\n",
        "tools.edit_bytes"
    ));
}

#[test]
fn edit_outline_surface() {
    insta::assert_snapshot!(overlay_screen(
        "ov-outline",
        "# One\nbody\n## Two\nmore\n# Three\n",
        "tools.edit_outline",
    ));
}

#[test]
fn text_info_panel() {
    insta::assert_snapshot!(overlay_screen(
        "ov-text-info",
        "one two three\nfour five\n",
        "tools.text_info",
    ));
}

#[test]
fn db_connections_chooser() {
    insta::assert_snapshot!(overlay_screen("ov-db", "", "db.connections"));
}

#[test]
fn theme_editor_overlay() {
    let _theme = DefaultTheme::hold();
    insta::assert_snapshot!(overlay_screen("ov-theme", "", "view.theme_edit"));
}

#[test]
fn merge_conflict_list_overlay() {
    let mut app = app_at("ov-conflict");
    type_str(
        &mut app,
        "a\n<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> topic\nz\n",
    );
    app.run_action("git.conflict_list");
    insta::assert_snapshot!(render_screen(&mut app, 100, 30));
}

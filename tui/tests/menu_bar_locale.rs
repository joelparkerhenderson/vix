//! The menu bar in a CJK locale: a click lands on the menu drawn under the
//! pointer. Titles such as 文件 take two screen cells per character, so the
//! layout and the hit-test must both count cells. The locale is process-wide,
//! so the test re-executes this binary to run alone in a child process.

use std::process::Command;

use ratatui::{Terminal, backend::TestBackend};
use vix::app::App;
use vix::settings::Settings;
use vix_input::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

/// Marks the child process that runs the body.
const CHILD_VAR: &str = "VIX_MENU_BAR_LOCALE_CHILD";

fn left_click(column: u16, row: u16) -> MouseEvent {
    MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column,
        row,
        modifiers: KeyModifiers::NONE,
    }
}

fn body() {
    rust_i18n::set_locale("zh");
    let home = std::env::var_os("HOME").expect("sandbox HOME");
    let root = std::path::Path::new(&home).join("work");
    std::fs::create_dir_all(&root).unwrap();
    let mut app = App::new(root, Settings::default());
    let mut term = Terminal::new(TestBackend::new(140, 30)).unwrap();
    term.draw(|f| vix::ui::draw(&mut app, f)).unwrap();
    let bar = app.layout.menu;
    let count = app.menu.defs().len();
    let mut wide = false;
    let mut end = bar.x;
    for i in 0..count {
        let defs = app.menu.defs();
        let title = defs[i].title();
        let cells = u16::try_from(unicode_width::UnicodeWidthStr::width(title.as_str())).unwrap();
        wide |= usize::from(cells) > title.chars().count();
        let x = vix::ui::menu_title_x_in(defs, bar, i, false);
        let w = vix::ui::menu_title_width_in(defs, bar, i);
        // Titles tile the bar in cells: each starts where the last ended
        // and is as wide as its drawn title plus padding.
        assert_eq!(x, end, "{title}");
        assert!(w > cells, "{title}: {w} cells for {cells}");
        end = x + w;
        // Drawn where the layout says: the first glyph one cell in.
        let first = title.chars().next().unwrap().to_string();
        assert_eq!(
            term.backend().buffer()[(x + 1, bar.y)].symbol(),
            first,
            "{title}"
        );
        // A click on the title's last cell opens this menu, and again closes it.
        let last = x + cells;
        app.on_mouse(left_click(last, bar.y));
        assert_eq!(app.menu.open, Some(i), "{title} at column {last}");
        app.on_mouse(left_click(last, bar.y));
        assert_eq!(app.menu.open, None, "{title}");
    }
    assert!(wide, "the zh menu titles are wide");
}

#[test]
fn a_cjk_menu_bar_click_opens_the_menu_drawn_there() {
    if std::env::var_os(CHILD_VAR).is_some() {
        body();
        return;
    }
    let base = vix_fileops::user_dirs::temp_dir()
        .join(format!("vix-menu-bar-locale-{}", std::process::id()));
    let home = base.join("home");
    let config = base.join("config");
    for dir in [&home, &config] {
        std::fs::create_dir_all(dir).unwrap();
    }
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            &crate::test_path(
                module_path!(),
                "a_cjk_menu_bar_click_opens_the_menu_drawn_there",
            ),
            "--nocapture",
        ])
        .current_dir(&home)
        .env(CHILD_VAR, "1")
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", &config)
        .env("XDG_DATA_HOME", home.join("data"))
        .env("APPDATA", &config)
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&base);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "the zh menu bar test failed:\n{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        stdout.contains("1 passed"),
        "the zh menu bar test did not run:\n{stdout}"
    );
}

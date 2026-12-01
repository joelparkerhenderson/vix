//! A tab with no file is titled with the translated "untitled" (`ui.untitled`),
//! not the English word. Its own test binary, because the locale is global.
#![allow(
    clippy::unwrap_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]

use vix_editor::editor::Editor;

#[test]
fn untitled_tab_title_follows_the_locale() {
    rust_i18n::set_locale("zh");
    let e = Editor::default();
    let tab = e.active_tab().unwrap();
    assert_eq!(tab.display_path(), "未命名");
    assert!(tab.title().contains("未命名"), "{}", tab.title());
    assert!(!tab.title().contains("untitled"), "{}", tab.title());

    rust_i18n::set_locale("de");
    assert_eq!(e.active_tab().unwrap().display_path(), "unbenannt");

    rust_i18n::set_locale("en");
    assert_eq!(e.active_tab().unwrap().display_path(), "untitled");
}

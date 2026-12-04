//! Drive the real `App` headlessly: open a scratch buffer (**File → New
//! Scratch Buffer**), type into it through key events, then undo and redo
//! through the same action ids the menus and keymaps run (T828).
//!
//! Self-checking: it panics if the typed text is not in the buffer, if
//! undo does not bring the buffer back to what it was, or if redo does not
//! bring the typing back.
//!
//! Run with: `cargo run --example scratch_undo`
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]
#![warn(clippy::pedantic)]

use ratatui::layout::Rect;
use vix::app::App;
use vix::settings::Settings;
use vix_input::{KeyCode, KeyEvent, KeyModifiers};

/// The active tab's whole text.
fn text(app: &App) -> String {
    app.editor.active_tab().expect("a tab is open").text()
}

/// Run `action` until the buffer reads `want`; returns how many runs it took.
fn run_until(app: &mut App, action: &str, want: &str) -> usize {
    for runs in 1..=20 {
        app.run_action(action);
        if text(app) == want {
            return runs;
        }
    }
    panic!("{action} never reached {want:?}; buffer is {:?}", text(app));
}

fn main() {
    // A scratch folder of our own, never the real home or config folder.
    let dir = vix_fileops::user_dirs::temp_dir()
        .join(format!("vix-example-scratch-undo-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create scratch dir");
    let mut app = App::new(dir.clone(), Settings::default());
    app.layout.editor = Rect::new(0, 0, 80, 24);

    // `file.scratch` is the action id behind File → New Scratch Buffer.
    app.run_action("file.scratch");
    let before = text(&app);
    println!("scratch buffer : {before:?}");

    for c in "hello, undo".chars() {
        app.on_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }
    let typed = text(&app);
    println!("after typing   : {typed:?}");
    assert!(
        typed.contains("hello, undo"),
        "the typing reached the buffer"
    );
    assert!(
        app.editor.active_tab().unwrap().dirty,
        "a typed buffer is dirty"
    );

    let undos = run_until(&mut app, "edit.undo", &before);
    println!("after {undos} undo(s): {:?}", text(&app));
    let redos = run_until(&mut app, "edit.redo", &typed);
    println!("after {redos} redo(s): {:?}", text(&app));
    assert_eq!(undos, redos, "every undo step has a redo step");

    std::fs::remove_dir_all(&dir).ok();
    println!("ok: scratch_undo");
}

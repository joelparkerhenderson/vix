//! T932: the first-launch welcome panel (and What's New, which shares it)
//! lets the keymap's quit chord through, so it quits as from the editor; the
//! workspace-trust question quits on `Ctrl+Q` without answering.

use vix_input::{KeyCode, KeyEvent, KeyModifiers};

use crate::app::cov4::{app_with, content, key, temp};
use crate::app::{App, AppFlags, ScriptTrustPrompt};
use crate::settings::Settings;

/// Every keymap id (`vix_keymap_model::KEYMAPS`).
const KEYMAPS: [&str; 14] = [
    "apple",
    "vscode-macos",
    "vscode-windows",
    "emacs",
    "vi",
    "spacemacs",
    "intellij-macos",
    "intellij-windows",
    "eclipse",
    "sublime",
    "zed",
    "fresh",
    "ttt",
    "helix",
];

fn ctrl(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
}

/// The quit sequences the keymaps bind, by name.
fn sequence(name: &str) -> Vec<KeyEvent> {
    let typed = |s: &str| s.chars().map(key).collect::<Vec<_>>();
    match name {
        "Ctrl+Q" => vec![ctrl('q')],
        "C-x C-c" => vec![ctrl('x'), ctrl('c')],
        ":qa" => {
            let mut keys = typed(":qa");
            keys.push(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
            keys
        }
        "SPC q q" => typed(" qq"),
        _ => unreachable!("no such sequence {name}"),
    }
}

fn app(keymap: &str) -> App {
    let mut settings = Settings::default();
    settings.keymap = keymap.into();
    app_with(&temp("t932"), settings)
}

/// Whether `seq` quits a fresh app in `keymap`, with the welcome panel open
/// or not.
fn quits(keymap: &str, seq: &str, welcome: bool) -> bool {
    let mut a = app(keymap);
    if welcome {
        a.open_welcome();
    }
    for k in sequence(seq) {
        a.on_key(k);
    }
    a.flags.contains(AppFlags::SHOULD_QUIT)
}

/// In every keymap, each quit sequence quits from the welcome panel exactly
/// when it quits from the editor, and every keymap but the three without a
/// quit key (`IntelliJ`, Eclipse, Sublime: **File → Quit**) has one.
#[test]
fn every_keymaps_quit_key_quits_from_the_welcome_panel() {
    let mut without = Vec::new();
    for keymap in KEYMAPS {
        let mut any = false;
        for seq in ["Ctrl+Q", "C-x C-c", ":qa", "SPC q q"] {
            let editor = quits(keymap, seq, false);
            assert_eq!(
                quits(keymap, seq, true),
                editor,
                "{keymap}: {seq} from the welcome panel"
            );
            any |= editor;
        }
        if !any {
            without.push(keymap);
        }
    }
    assert_eq!(
        without,
        ["intellij-macos", "intellij-windows", "eclipse", "sublime"]
    );
}

/// In a keymap with no quit key, the File menu's `Alt` mnemonic still opens
/// the menu (where **Quit** is) from the welcome panel, which closes.
#[test]
fn a_menu_mnemonic_closes_the_welcome_panel_and_opens_the_menu() {
    for keymap in ["intellij-macos", "eclipse", "sublime"] {
        let mut a = app(keymap);
        a.open_welcome();
        a.on_key(KeyEvent::new(KeyCode::Char('f'), KeyModifiers::ALT));
        assert!(a.welcome.is_none(), "{keymap}: the welcome panel closed");
        assert!(a.menu.is_open(), "{keymap}: the File menu opened");
    }
}

/// `Ctrl+Q` from the welcome panel with unsaved changes asks first, as
/// from the editor, and does not quit.
#[test]
fn quitting_from_the_welcome_panel_still_asks_about_unsaved_changes() {
    let dir = temp("t932-unsaved");
    let file = dir.join("a.txt");
    std::fs::write(&file, "a\n").unwrap();
    let mut a = app_with(&dir, Settings::default());
    a.open_initial(&file);
    a.on_key(key('x'));
    assert!(a.editor.tabs.iter().any(|t| t.dirty));
    a.open_welcome();
    a.on_key(ctrl('q'));
    assert!(a.welcome.is_none());
    assert!(a.unsaved.is_some(), "the unsaved-changes question is asked");
    assert!(!a.flags.contains(AppFlags::SHOULD_QUIT));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Plain keys the panel has no use for stay with it: nothing is typed into
/// the buffer behind it, and it stays open. `:` is plain text outside the
/// modal keymaps.
#[test]
fn plain_keys_stay_with_the_welcome_panel() {
    let dir = temp("t932-plain");
    let file = dir.join("a.txt");
    std::fs::write(&file, "a\n").unwrap();
    let mut a = app_with(&dir, Settings::default());
    a.open_initial(&file);
    a.open_welcome();
    for c in ['x', ':', '1'] {
        a.on_key(key(c));
    }
    assert!(a.welcome.is_some());
    assert_eq!(content(&mut a), "a\n");
    let _ = std::fs::remove_dir_all(&dir);
}

fn trust_prompt(a: &mut App) {
    a.script_trust = Some(ScriptTrustPrompt {
        count: 1,
        settings: false,
        env: false,
        language_server: None,
    });
}

/// The workspace-trust question quits on the keymap's `Ctrl+Q` without
/// recording an answer; other keys still do nothing.
#[test]
fn the_trust_question_quits_on_ctrl_q_without_answering() {
    let mut a = app("apple");
    trust_prompt(&mut a);
    a.on_key(key('x'));
    assert!(a.script_trust.is_some());
    a.on_key(ctrl('q'));
    assert!(a.script_trust.is_none());
    assert!(a.flags.contains(AppFlags::SHOULD_QUIT));
    assert!(!a.project_scripts_trusted(), "nothing was trusted");
    assert!(!a.project_trust_declined(), "nothing was declined");
    // In Emacs `Ctrl+Q` is not quit, so the question stays.
    let mut e = app("emacs");
    trust_prompt(&mut e);
    e.on_key(ctrl('q'));
    assert!(e.script_trust.is_some());
    assert!(!e.flags.contains(AppFlags::SHOULD_QUIT));
}

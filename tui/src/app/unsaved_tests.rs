//! T957, T958: nothing that closes every tab discards unsaved text without
//! asking.

use std::path::{Path, PathBuf};

use vix_input::{KeyCode, KeyModifiers};

use crate::app::chooser::Chooser;
use crate::app::cov4::{app_at, code, key, temp};
use crate::app::{App, WorkspaceChooser};

fn file(dir: &Path, name: &str, text: &str) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, text).unwrap();
    p
}

/// Open `path` and type `x` at its start.
fn open_and_type(app: &mut App, path: &Path) {
    app.open_path(path, false);
    app.focus = crate::app::Focus::Editor;
    app.on_key(key('x'));
}

fn texts(app: &App) -> Vec<(String, bool)> {
    app.editor
        .tabs
        .iter()
        .map(|t| (t.text(), t.dirty))
        .collect()
}

/// An app in a fresh folder with a dirty named file and a dirty untitled
/// buffer, and another folder to switch to.
fn two_drafts(name: &str) -> (App, PathBuf, PathBuf, PathBuf) {
    let dir = temp(name);
    let other = temp(&format!("{name}-other"));
    let a = file(&dir, "a.txt", "one\n");
    let mut app = app_at(&dir).with_session_path(dir.join("session.toml"));
    open_and_type(&mut app, &a);
    app.run_action("file.new");
    app.on_key(key('y'));
    (app, dir, other, a)
}

fn choose_project(app: &mut App, root: &Path) {
    app.chooser = Some(Chooser::Workspace(WorkspaceChooser {
        roots: vec![root.to_string_lossy().into_owned()],
        selected: 0,
    }));
    app.on_key(code(KeyCode::Enter));
}

#[test]
fn switching_projects_asks_before_discarding_and_cancel_keeps_everything() {
    let (mut app, dir, other, a) = two_drafts("unsaved-switch-cancel");
    let before = texts(&app);
    choose_project(&mut app, &other);
    assert!(app.unsaved.is_some(), "asks about the first dirty tab");
    assert_eq!(app.root, dir);
    // Discard the first, cancel on the second: nothing changes at all.
    app.on_key(key('d'));
    app.on_key(code(KeyCode::Esc));
    assert!(app.unsaved.is_none());
    assert_eq!(app.root, dir);
    assert_eq!(texts(&app), before, "both drafts are still dirty");
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "one\n");
}

#[test]
fn switching_projects_goes_ahead_once_every_draft_is_answered() {
    let (mut app, _dir, other, a) = two_drafts("unsaved-switch-go");
    choose_project(&mut app, &other);
    app.on_key(key('s'));
    app.on_key(key('d'));
    assert!(app.unsaved.is_none());
    assert_eq!(app.root, other);
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "xone\n");
}

#[test]
fn opening_a_workspace_file_asks_first_and_still_opens_its_files() {
    let (mut app, dir, other, _a) = two_drafts("unsaved-workspace");
    let b = file(&other, "b.txt", "two\n");
    let ws = crate::workspace::Workspace {
        folders: vec![other.to_string_lossy().into_owned()],
        files: vec![b.to_string_lossy().into_owned()],
    };
    let ws_path = dir.join(format!("w.{}", crate::workspace::EXTENSION));
    ws.save(&ws_path).unwrap();
    app.workspace_open(&ws_path.to_string_lossy());
    assert!(app.unsaved.is_some());
    assert_eq!(app.root, dir);
    app.on_key(key('d'));
    app.on_key(key('d'));
    assert_eq!(app.root, other);
    assert_eq!(app.active_path(), Some(b));
}

#[test]
fn close_all_tabs_asks_for_each_dirty_tab() {
    let (mut app, _dir, _other, a) = two_drafts("unsaved-close-all");
    app.run_action("file.close_all");
    assert!(app.unsaved.is_some());
    assert_eq!(app.editor.tabs.len(), 2, "nothing is closed yet");
    app.on_key(key('c'));
    assert_eq!(app.editor.tabs.len(), 2);
    app.run_action("file.close_all");
    app.on_key(key('d'));
    app.on_key(key('d'));
    assert!(app.unsaved.is_none());
    assert_eq!(app.editor.tabs.len(), 1);
    assert_eq!(texts(&app), [(String::new(), false)]);
    assert!(!app.flags.contains(crate::app::AppFlags::SHOULD_QUIT));
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "one\n");
}

#[test]
fn a_save_that_cannot_finish_stops_the_switch() {
    let (mut app, dir, other, _a) = two_drafts("unsaved-save-as");
    choose_project(&mut app, &other);
    app.on_key(key('d'));
    // The untitled buffer routes to Save As; cancelling it ends the switch.
    app.on_key(key('s'));
    assert!(app.prompt.is_some(), "Save As is asked");
    app.on_key(code(KeyCode::Esc));
    assert_eq!(app.root, dir);
    assert!(app.editor.tabs.iter().all(|t| t.dirty), "{:?}", texts(&app));
    // A later quit walk does not inherit the abandoned switch.
    app.on_key(vix_input::KeyEvent::new(
        KeyCode::Char('q'),
        KeyModifiers::CONTROL,
    ));
    assert_eq!(app.root, dir);
}

#[test]
fn quit_cancelled_after_a_discard_leaves_that_tab_dirty() {
    let (mut app, _dir, _other, _a) = two_drafts("unsaved-quit-cancel");
    let before = texts(&app);
    app.run_action("file.quit");
    app.on_key(key('d'));
    app.on_key(code(KeyCode::Esc));
    assert_eq!(texts(&app), before);
    assert!(!app.flags.contains(crate::app::AppFlags::SHOULD_QUIT));
}

#[cfg_attr(not(unix), ignore = "an ssh target cannot spell a Windows path")]
#[test]
fn text_typed_while_a_remote_connects_is_asked_about() {
    use crate::app::AfterUnsaved;
    use crate::app::remote_session::Connected;
    let (mut app, dir, other, _a) = two_drafts("unsaved-remote");
    let before = texts(&app);
    let url = format!("ssh://me@box{}", other.display());
    let target = vix_authority::ssh::SshTarget::parse(&url).unwrap();
    app.ask_unsaved_before(AfterUnsaved::EnterRemote(Box::new(Connected {
        authority: std::sync::Arc::new(vix_authority::LocalAuthority),
        target: vix_authority::remote::RemoteTarget::Ssh(target),
        file: None,
        agent_note: None,
        trusted: false,
    })));
    assert!(app.unsaved.is_some());
    // Cancel drops the connection; nothing was installed or re-rooted.
    app.on_key(code(KeyCode::Esc));
    assert_eq!(app.root, dir);
    assert_eq!(texts(&app), before);
}

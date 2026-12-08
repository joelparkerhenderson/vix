//! T970: what workspace replace says when it cannot apply a target.

use std::fs;

use crate::app::cov4::{app_at, temp};
use crate::app::{App, ReplaceReview, ReviewOrigin};

/// The texts of the messages so far.
fn messages(app: &App) -> String {
    app.messages
        .items
        .iter()
        .map(|m| m.text.clone())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn an_unreadable_target_is_not_called_changed_or_offered_again() {
    let dir = temp("t970-unreadable");
    let target = dir.join("now-a-directory");
    fs::create_dir_all(&target).unwrap();
    let mut app = app_at(&dir);
    let mut review = ReplaceReview::new(ReviewOrigin::Text, false);
    review.push(1, "old");
    let applied = app.apply_reviewed(&[(target, "new".to_string())], &review);
    assert!(applied.conflicted.is_empty() && applied.files.is_empty());
    let said = messages(&app);
    assert!(said.contains("now-a-directory"), "{said}");
    assert!(!said.contains("changed since the preview"), "{said}");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_clean_tab_behind_the_disk_is_planned_from_what_will_be_replaced() {
    let dir = temp("t970-stale");
    let a = dir.join("a.txt");
    fs::write(&a, "one cat\n").unwrap();
    let mut app = app_at(&dir);
    app.open_path(&a, false);
    // Another program rewrites it; the tab has not been reloaded yet.
    fs::write(&a, "two cat\n").unwrap();
    let pattern = vix_structural_replace::Pattern::compile("cat").unwrap();
    app.file_index = vec![a.clone()];
    assert!(app.plan_structural_workspace(&pattern, "dog", None));
    let plan = app.replace_confirm.take().unwrap().plan;
    let review = app.replace_review.take().unwrap();
    let applied = app.apply_reviewed(&plan, &review);
    assert!(applied.conflicted.is_empty(), "{}", messages(&app));
    assert_eq!(fs::read_to_string(&a).unwrap(), "two dog\n");
    assert_eq!(app.editor.active_tab().unwrap().text(), "two dog\n");
    fs::remove_dir_all(&dir).ok();
}

#[cfg(unix)]
#[test]
fn a_file_read_only_on_disk_is_not_overwritten() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = temp("t970-locked");
    let a = dir.join("a.txt");
    fs::write(&a, "cat\n").unwrap();
    fs::set_permissions(&a, fs::Permissions::from_mode(0o444)).unwrap();
    let mut app = app_at(&dir);
    let mut review = ReplaceReview::new(ReviewOrigin::Text, false);
    review.push(1, "cat\n");
    let applied = app.apply_reviewed(&[(a.clone(), "dog\n".to_string())], &review);
    assert_eq!(
        fs::read_to_string(&a).unwrap(),
        "cat\n",
        "{}",
        messages(&app)
    );
    assert_eq!(applied.files, []);
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn t986_replace_in_files_finds_match_added_on_disk_for_clean_tab() {
    let dir = temp("t986-stale-clean");
    let open_clean = dir.join("open.txt");
    let closed = dir.join("closed.txt");
    let dirty_file = dir.join("dirty.txt");
    fs::write(&open_clean, "old\n").unwrap();
    fs::write(&closed, "cat\n").unwrap();
    fs::write(&dirty_file, "cat\n").unwrap();

    let mut app = app_at(&dir);
    app.open_path(&open_clean, false);
    app.open_path(&dirty_file, false);
    // Make dirty_file unsaved with text that no longer contains `cat`.
    app.editor
        .active_tab_mut()
        .unwrap()
        .editor
        .set_content("unsaved\n");
    app.editor.active_tab_mut().unwrap().dirty = true;

    // External process updates open_clean on disk to `cat\n` while clean tab still shows `old\n`.
    fs::write(&open_clean, "cat\n").unwrap();

    app.file_index = vec![open_clean.clone(), closed.clone(), dirty_file.clone()];
    app.run_action("search.workspace_replace");
    let ps = app.workspace_search.as_mut().unwrap();
    ps.query = "cat".to_string();
    ps.replace = "dog".to_string();
    assert!(
        app.plan_text_replace(None),
        "expected replace preview to open"
    );
    let plan = app.replace_confirm.take().unwrap().plan;
    let paths: Vec<_> = plan.iter().map(|(p, _)| p.clone()).collect();
    assert!(
        paths.contains(&open_clean) && paths.contains(&closed),
        "expected both open_clean and closed in plan, got {paths:?}"
    );
    assert!(
        !paths.contains(&dirty_file),
        "dirty tab text takes precedence over disk: {paths:?}"
    );
    let review = app.replace_review.take().unwrap();
    let applied = app.apply_reviewed(&plan, &review);
    assert!(applied.conflicted.is_empty(), "{}", messages(&app));
    assert_eq!(fs::read_to_string(&open_clean).unwrap(), "dog\n");
    assert_eq!(fs::read_to_string(&closed).unwrap(), "dog\n");
    assert_eq!(app.editor.tabs[0].text(), "dog\n");
    assert_eq!(app.editor.tabs[1].text(), "unsaved\n");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn t987_replace_in_files_matches_multiline_regex_across_files() {
    use vix_input::{KeyCode, KeyEvent, KeyModifiers};
    let dir = temp("t987-multiline");
    let first = dir.join("first.txt");
    let second = dir.join("second.txt");
    fs::write(&first, "A\nB\n").unwrap();
    fs::write(&second, "A\nB\nZ\n").unwrap();

    let mut app = app_at(&dir);
    app.file_index = vec![first.clone(), second.clone()];
    app.run_action("search.workspace_replace");
    let ps = app.workspace_search.as_mut().unwrap();
    ps.flags.insert(crate::app::WorkspaceFlags::REGEX);
    ps.query = r"A\nB|Z".to_string();
    ps.replace = "X".to_string();
    // Trigger workspace search first (populated ScanMemo) before planning replace.
    app.run_workspace_search();
    app.wait_for_workspace_search();

    app.on_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
    app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));

    let rc = app
        .replace_confirm
        .take()
        .expect("multiline replace preview must open");
    assert_eq!(
        rc.replaced, 3,
        "expected 3 replacements across 2 files, got {:?}",
        rc.lines
    );
    assert_eq!(rc.plan.len(), 2, "{:?}", rc.lines);
    let review = app.replace_review.take().unwrap();
    let applied = app.apply_reviewed(&rc.plan, &review);
    assert!(applied.conflicted.is_empty(), "{}", messages(&app));
    assert_eq!(fs::read_to_string(&first).unwrap(), "X\n");
    assert_eq!(fs::read_to_string(&second).unwrap(), "X\nX\n");
    fs::remove_dir_all(&dir).ok();
}

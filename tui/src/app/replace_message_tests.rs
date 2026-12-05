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

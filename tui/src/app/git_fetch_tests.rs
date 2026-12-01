//! Git commands that may fetch, off the UI thread in a partial clone (T800f):
//! the synchronous path in a full clone, every command on a worker when the
//! repository is (marked) partial, a newer request replacing an older one, and
//! a real `--filter=blob:none` clone of a local filtering remote end to end.

use vix_input::KeyCode;

use crate::app::App;
use crate::app::git::tests::{app_at, git, goto_line, key, last_error, repo, temp};

/// A repository whose `a.txt` has three commits, and an app with it open.
fn three_commits(tag: &str) -> (std::path::PathBuf, App) {
    let d = repo(tag, &[("a.txt", "one\n")]);
    std::fs::write(d.join("a.txt"), "one\ntwo\n").unwrap();
    git(&d, &["commit", "-qam", "second"]);
    std::fs::write(d.join("a.txt"), "one\ntwo\nthree\n").unwrap();
    git(&d, &["commit", "-qam", "third"]);
    let mut app = app_at(&d);
    app.open_initial(&d.join("a.txt"));
    (d, app)
}

/// Mark `d` as a partial clone, as `vix_git::is_partial_clone` would.
fn mark_partial(app: &mut App, d: &std::path::Path) {
    app.git_fetch.partial.insert(d.to_path_buf(), true);
}

fn fetching() -> String {
    t!("status.git_fetching").to_string()
}

#[test]
fn a_full_clone_runs_each_command_at_once() {
    let (d, mut app) = three_commits("gf-full");
    goto_line(&mut app, 2); // 0-based: line 3
    app.run_git_action("git.blame");
    assert!(!app.git_fetch_busy());
    assert!(app.status.contains("third"), "{}", app.status);
    assert_eq!(app.git_fetch.partial.get(&d), Some(&false), "asked once");
    app.run_git_action("git.file_history");
    assert_eq!(app.git_log.as_ref().unwrap().entries.len(), 3);
    assert_eq!(app.git_fetch.started, 0, "nothing went to a worker");
}

#[test]
fn a_partial_clone_blames_on_a_worker_and_shows_the_answer_when_it_lands() {
    let (d, mut app) = three_commits("gf-blame");
    mark_partial(&mut app, &d);
    goto_line(&mut app, 0);
    app.run_git_action("git.blame");
    assert_eq!(app.status, fetching(), "the action returns at once");
    assert!(app.git_fetch_busy());
    assert!(
        app.poll_interval() <= std::time::Duration::from_millis(50),
        "the loop ticks soon while a command runs"
    );
    app.wait_for_git_fetch();
    assert!(!app.git_fetch_busy());
    assert!(app.status.contains("seed"), "{}", app.status);
    assert_eq!(app.git_fetch.started, 1);
}

#[test]
fn a_partial_clone_opens_file_history_and_a_commit_diff_from_a_worker() {
    let (d, mut app) = three_commits("gf-history");
    mark_partial(&mut app, &d);
    app.run_git_action("git.file_history");
    assert!(app.git_log.is_none(), "not open until the log lands");
    assert_eq!(app.status, fetching());
    app.wait_for_git_fetch();
    assert_eq!(app.git_log.as_ref().unwrap().entries.len(), 3);
    assert!(app.status.is_empty(), "the fetching status is cleared");

    app.git_log_key(key(KeyCode::Enter));
    assert!(app.git_log.is_some(), "the log stays until the diff lands");
    app.wait_for_git_fetch();
    assert!(app.git_log.is_none());
    let tab = app.editor.active_tab().unwrap();
    assert!(tab.title().ends_with(" a.txt"), "{}", tab.title());
    assert!(tab.text().contains("+three"), "{}", tab.text());
}

#[test]
fn a_partial_clone_opens_a_file_at_a_revision_from_a_worker() {
    let (d, mut app) = three_commits("gf-revision");
    mark_partial(&mut app, &d);
    app.git_open_at_revision("HEAD~2");
    assert_eq!(app.status, fetching());
    app.wait_for_git_fetch();
    let tab = app.editor.active_tab().unwrap();
    assert!(tab.read_only);
    assert!(tab.title().contains("a.txt @ "), "{}", tab.title());
    assert_eq!(tab.text(), "one\n");

    app.git_open_at_revision("no-such-rev");
    app.wait_for_git_fetch();
    assert_eq!(
        last_error(&app),
        t!("msg.git_revision_not_found", revision = "no-such-rev").to_string()
    );
}

#[test]
fn a_partial_clone_opens_a_graph_diff_from_a_worker() {
    let (d, mut app) = three_commits("gf-graph");
    mark_partial(&mut app, &d);
    app.run_git_action("git.graph");
    assert!(app.git_graph.is_some());
    app.git_graph_key(key(KeyCode::Enter));
    assert!(
        app.git_graph.is_some(),
        "the graph stays until the diff lands"
    );
    app.wait_for_git_fetch();
    assert!(app.git_graph.is_none());
    let tab = app.editor.active_tab().unwrap();
    assert!(tab.title().ends_with(" graph"), "{}", tab.title());
}

#[test]
fn a_newer_request_replaces_the_one_in_flight() {
    let (d, mut app) = three_commits("gf-replace");
    mark_partial(&mut app, &d);
    goto_line(&mut app, 0);
    app.run_git_action("git.blame");
    app.run_git_action("git.file_history");
    app.wait_for_git_fetch();
    assert!(!app.git_fetch_busy(), "one command at a time");
    assert!(app.git_log.is_some(), "the newer request's answer is shown");
    assert!(!app.status.contains("seed"), "the older blame is dropped");
    app.poll_git_fetch(); // nothing left to land
    assert_eq!(app.git_fetch.started, 2);
}

/// A real partial clone: a local origin that allows filters, cloned with
/// `--filter=blob:none` over `file://`, so blaming an old line fetches the
/// blobs it needs from the promisor remote.
#[cfg(unix)]
#[test]
fn a_real_partial_clone_is_detected_and_blames_on_a_worker() {
    let origin = repo("gf-origin", &[("a.txt", "one\n")]);
    std::fs::write(origin.join("a.txt"), "one\ntwo\n").unwrap();
    git(&origin, &["commit", "-qam", "second"]);
    git(&origin, &["config", "uploadpack.allowFilter", "true"]);
    let parent = temp("gf-clone");
    let url = format!("file://{}", origin.display());
    if let Err(e) = crate::git::run(
        &parent,
        &["clone", "-q", "--filter=blob:none", &url, "clone"],
    ) {
        eprintln!("skipped: this git cannot make a partial clone: {e}");
        return;
    }
    let clone = parent.join("clone");
    assert!(crate::git::is_partial_clone(&clone));
    assert!(!crate::git::is_partial_clone(&origin));
    assert!(!crate::git::is_partial_clone(&parent), "not a repository");

    let mut app = app_at(&clone);
    app.open_initial(&clone.join("a.txt"));
    goto_line(&mut app, 0);
    app.run_git_action("git.blame");
    assert_eq!(app.status, fetching());
    app.wait_for_git_fetch();
    assert!(app.status.contains("seed"), "{}", app.status);
}

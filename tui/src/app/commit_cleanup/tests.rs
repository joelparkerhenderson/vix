//! Cleanup before commit (T938) against real scratch repositories: each test
//! builds a throwaway repo with the git-panel helpers (local config, no
//! signing, no hooks) and drives the real `App`.

use std::collections::VecDeque;
use std::path::Path;
use std::time::{Duration, Instant};

use super::{CommitCleanup, LspFile, LspStep};
use crate::app::App;
use crate::app::git::tests::{app_at, app_with, git, repo};
use crate::lsp_core::{Position, Range};

/// The text of `name` as the last commit holds it.
fn committed(dir: &Path, name: &str) -> String {
    crate::git::show_file_at(dir, "HEAD", name).unwrap()
}

/// Every message in the drawer, newest last.
fn messages(app: &App) -> Vec<String> {
    app.messages.items.iter().map(|m| m.text.clone()).collect()
}

fn range(l0: u32, c0: u32, l1: u32, c1: u32) -> Range {
    Range {
        start: Position {
            line: l0,
            character: c0,
        },
        end: Position {
            line: l1,
            character: c1,
        },
    }
}

#[test]
fn cleanup_on_commit_cleans_and_restages_fully_staged_files_and_skips_partly_staged_ones() {
    let d = repo(
        "cc-clean",
        &[("a.txt", "a\n"), ("b.txt", "b\n"), ("keep.txt", "k\n")],
    );
    // a.txt: fully staged, with trailing whitespace and blank lines at the end.
    std::fs::write(d.join("a.txt"), "a  \nmore\t\n\n\n").unwrap();
    // b.txt: staged, then changed again: partly staged.
    std::fs::write(d.join("b.txt"), "b2  \n").unwrap();
    // new.txt: a new file without a final newline.
    std::fs::write(d.join("new.txt"), "fresh").unwrap();
    git(&d, &["add", "a.txt", "b.txt", "new.txt"]);
    std::fs::write(d.join("b.txt"), "b2  \nunstaged  \n").unwrap();
    // keep.txt: changed but not staged: never touched.
    std::fs::write(d.join("keep.txt"), "k  \n").unwrap();

    let mut app = app_at(&d);
    app.settings.commit.cleanup_on_commit = true;
    app.git_commit("clean up");

    assert_eq!(app.status, t!("status.git_committed").to_string());
    assert!(app.commit_cleanup.is_none(), "nothing waits on a server");
    assert_eq!(committed(&d, "a.txt"), "a\nmore\n");
    assert_eq!(committed(&d, "new.txt"), "fresh\n");
    assert_eq!(
        std::fs::read_to_string(d.join("a.txt")).unwrap(),
        "a\nmore\n",
        "the working copy is what was committed"
    );
    // The partly staged file is committed as staged and keeps its unstaged hunk.
    assert_eq!(committed(&d, "b.txt"), "b2  \n");
    assert_eq!(
        std::fs::read_to_string(d.join("b.txt")).unwrap(),
        "b2  \nunstaged  \n"
    );
    assert_eq!(
        std::fs::read_to_string(d.join("keep.txt")).unwrap(),
        "k  \n"
    );
    assert_eq!(committed(&d, "keep.txt"), "k\n");
    let msgs = messages(&app);
    assert!(
        msgs.contains(&t!("msg.commit_cleanup_changed", files = "a.txt, new.txt").to_string()),
        "{msgs:?}"
    );
    assert!(
        msgs.contains(&t!("msg.commit_cleanup_skipped_partial", files = "b.txt").to_string()),
        "{msgs:?}"
    );
}

#[test]
fn cleanup_on_commit_is_off_by_default() {
    let d = repo("cc-off", &[("a.txt", "a\n")]);
    std::fs::write(d.join("a.txt"), "a  \n\n").unwrap();
    git(&d, &["add", "a.txt"]);
    let mut app = app_at(&d);
    assert!(!app.settings.commit.cleanup_on_commit);
    app.git_commit("as is");
    assert_eq!(app.status, t!("status.git_committed").to_string());
    assert_eq!(committed(&d, "a.txt"), "a  \n\n");
}

#[test]
fn a_clean_staged_file_is_reported_as_nothing_to_change() {
    let d = repo("cc-nothing", &[("a.txt", "a\n")]);
    std::fs::write(d.join("a.txt"), "b\n").unwrap();
    git(&d, &["add", "a.txt"]);
    let mut app = app_at(&d);
    app.settings.commit.cleanup_on_commit = true;
    app.git_commit("tidy already");
    assert_eq!(committed(&d, "a.txt"), "b\n");
    assert!(messages(&app).contains(&t!("msg.commit_cleanup_nothing").to_string()));
}

#[test]
fn a_file_with_unsaved_edits_is_skipped_and_its_clean_open_tab_is_reloaded() {
    let (d, mut app) = app_with("cc-unsaved", &[("a.txt", "a\n"), ("b.txt", "b\n")]);
    app.open_initial(&d.join("b.txt"));
    std::fs::write(d.join("a.txt"), "a  \n").unwrap();
    std::fs::write(d.join("b.txt"), "b  \n").unwrap();
    git(&d, &["add", "a.txt", "b.txt"]);
    app.reload_clean_buffers();
    // a.txt's tab has an edit not saved yet; b.txt's tab is clean.
    let a_tab = app
        .editor
        .tabs
        .iter()
        .position(|t| t.path.as_deref().is_some_and(|p| p.ends_with("a.txt")))
        .unwrap();
    app.editor.tabs[a_tab].dirty = true;
    app.settings.commit.cleanup_on_commit = true;
    app.git_commit("skip unsaved");

    assert_eq!(committed(&d, "a.txt"), "a  \n", "left as staged");
    assert_eq!(committed(&d, "b.txt"), "b\n");
    let b_tab = app
        .editor
        .tabs
        .iter()
        .find(|t| t.path.as_deref().is_some_and(|p| p.ends_with("b.txt")))
        .unwrap();
    assert_eq!(b_tab.text(), "b\n", "the clean tab shows the cleaned file");
    assert!(
        messages(&app)
            .contains(&t!("msg.commit_cleanup_skipped_unsaved", files = "a.txt").to_string())
    );
}

/// A repo with `a.txt` staged and open in a clean tab, and a cleanup waiting
/// to run the language-server steps on it.
fn lsp_pending(tag: &str) -> (std::path::PathBuf, App, std::path::PathBuf) {
    let (d, mut app) = app_with(tag, &[("a.txt", "one\n")]);
    std::fs::write(d.join("a.txt"), "use b;\nuse a;\nfn  x() {}\n").unwrap();
    git(&d, &["add", "a.txt"]);
    app.reload_clean_buffers();
    let path = app.editor.active_tab().unwrap().path.clone().unwrap();
    let mut cc = CommitCleanup::new("lsp steps", app.editor.active);
    cc.queue = VecDeque::from([LspFile {
        path: path.clone(),
        rel: "a.txt".to_string(),
        before: "use b;\nuse a;\nfn  x() {}\n".to_string(),
        format: true,
    }]);
    app.commit_cleanup = Some(cc);
    app.advance_commit_cleanup();
    (d, app, path)
}

/// The step the pending cleanup is in.
fn step(app: &App) -> Option<LspStep> {
    app.commit_cleanup
        .as_ref()
        .and_then(|cc| cc.current.as_ref())
        .map(|(_, s, _)| *s)
}

#[test]
fn organize_imports_then_formatting_land_before_the_commit() {
    let (d, mut app, path) = lsp_pending("cc-lsp");
    assert_eq!(step(&app), Some(LspStep::Organize));
    assert!(app.commit_cleanup_pending());
    // The organize-imports reply swaps the two `use` lines.
    let organize = vec![(
        "Organize Imports".to_string(),
        vec![(
            path.clone(),
            vec![(range(0, 0, 2, 0), "use a;\nuse b;\n".to_string())],
        )],
    )];
    app.commit_cleanup_code_actions(organize);
    assert_eq!(step(&app), Some(LspStep::Format));
    // A formatting reply for another file does not finish this one.
    app.commit_cleanup_formatted(Path::new("/elsewhere.txt"));
    assert_eq!(step(&app), Some(LspStep::Format));
    // The formatting reply, against the text just synced.
    let rev = app.editor.active_tab().unwrap().editor.revision();
    app.lsp_synced.insert(path.clone(), rev);
    app.apply_lsp_edits(&path, &[(range(2, 2, 2, 4), " ".to_string())]);

    assert!(app.commit_cleanup.is_none());
    assert_eq!(app.status, t!("status.git_committed").to_string());
    assert_eq!(committed(&d, "a.txt"), "use a;\nuse b;\nfn x() {}\n");
    assert!(
        messages(&app).contains(&t!("msg.commit_cleanup_changed", files = "a.txt").to_string())
    );
}

#[test]
fn a_server_that_does_not_answer_is_skipped_and_a_late_reply_changes_nothing() {
    let (d, mut app, path) = lsp_pending("cc-timeout");
    let later = Instant::now()
        .checked_add(Duration::from_secs(3600))
        .unwrap();
    // Organize gets no answer in time: on to formatting.
    app.poll_commit_cleanup_at(later);
    assert_eq!(step(&app), Some(LspStep::Format));
    // A late organize reply is ignored.
    let late = vec![(
        "Organize Imports".to_string(),
        vec![(path, vec![(range(0, 0, 0, 0), "late\n".to_string())])],
    )];
    app.commit_cleanup_code_actions(late);
    assert_eq!(step(&app), Some(LspStep::Format));
    // Formatting gets no answer either: commit the file as it is.
    app.poll_commit_cleanup_at(later);
    assert!(app.commit_cleanup.is_none());
    assert_eq!(committed(&d, "a.txt"), "use b;\nuse a;\nfn  x() {}\n");
    assert!(messages(&app).contains(&t!("msg.commit_cleanup_nothing").to_string()));
    // Nothing is pending now, so polling again does nothing.
    app.poll_commit_cleanup();
    assert!(app.commit_cleanup.is_none());
}

#[test]
fn a_second_commit_while_one_cleans_up_is_refused() {
    let (_d, mut app, _path) = lsp_pending("cc-busy");
    app.settings.commit.cleanup_on_commit = true;
    app.git_commit("again");
    assert_eq!(app.status, t!("status.commit_cleanup_busy").to_string());
    assert!(app.commit_cleanup.is_some());
}

#[test]
fn a_tab_closed_while_waiting_is_skipped() {
    let (d, mut app, _path) = lsp_pending("cc-closed");
    // The file in its step: its tab closes, and the step times out.
    app.editor.tabs.clear();
    let later = Instant::now()
        .checked_add(Duration::from_secs(3600))
        .unwrap();
    app.poll_commit_cleanup_at(later);
    app.poll_commit_cleanup_at(later);
    assert!(app.commit_cleanup.is_none());
    assert_eq!(committed(&d, "a.txt"), "use b;\nuse a;\nfn  x() {}\n");
}

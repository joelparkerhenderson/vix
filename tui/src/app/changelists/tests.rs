//! Changelists (T941) against real scratch repositories: each test builds a
//! throwaway repo with the git-panel helpers (local config, no signing, no
//! hooks) and drives the real `App`.

use std::path::Path;

use vix_input::KeyCode;

use crate::app::App;
use crate::app::git::tests::{app_at, ch, click, git, key, render, repo};
use crate::app::{GitPanelLine, PromptKind};

/// Choose the chooser row that starts with `label`.
fn choose(app: &mut App, label: &str) {
    let open = app
        .choice_list
        .as_mut()
        .expect("a changelist chooser is open");
    let idx = open
        .panel
        .rows
        .iter()
        .position(|r| r.starts_with(label))
        .unwrap_or_else(|| panic!("no row {label:?} in {:?}", open.panel.rows));
    assert!(open.panel.select_index(idx));
    app.on_key(key(KeyCode::Enter));
}

/// Answer the open prompt with `text`.
fn answer(app: &mut App, text: &str) {
    app.prompt.as_mut().expect("a prompt is open").input = text.to_string();
    app.on_key(key(KeyCode::Enter));
}

/// Select the panel row showing `path`.
fn select(app: &mut App, path: &str) {
    let idx = app
        .git_panel_rows()
        .iter()
        .position(|r| r.path == path)
        .unwrap_or_else(|| panic!("{path} is not listed"));
    app.git_panel.as_mut().unwrap().selected = idx;
}

/// `git stash list` as text.
fn stashes(dir: &Path) -> String {
    git(dir, &["stash", "list"])
}

#[test]
fn changelists_group_the_panel_move_files_and_survive_a_restart() {
    let d = repo(
        "cl-group",
        &[("a.txt", "a\n"), ("b.txt", "b\n"), ("c.txt", "c\n")],
    );
    for f in ["a.txt", "b.txt", "c.txt"] {
        std::fs::write(d.join(f), "changed\n").unwrap();
    }
    let mut app = app_at(&d);
    app.run_action("git.changes");
    assert!(app.git_panel.is_some());
    // Only the default list: no headers, the panel looks as before.
    assert_eq!(
        app.git_panel_lines(),
        [
            GitPanelLine::File(0),
            GitPanelLine::File(1),
            GitPanelLine::File(2)
        ]
    );

    // n: a new list, named at the prompt.
    app.on_key(ch('n'));
    assert!(
        app.prompt
            .as_ref()
            .is_some_and(|p| p.kind == PromptKind::GitChangelistNew)
    );
    answer(&mut app, "feature");
    assert_eq!(
        app.status,
        t!("status.changelist_created", list = "feature").to_string()
    );
    // An empty or repeated name is refused.
    app.on_key(ch('n'));
    answer(&mut app, "feature");
    assert_eq!(
        app.status,
        t!("status.changelist_exists", list = "feature").to_string()
    );

    // m: move b.txt into it through the chooser.
    select(&mut app, "b.txt");
    app.on_key(ch('m'));
    choose(&mut app, "feature");
    assert_eq!(app.changelists.list_of("b.txt"), "feature");
    assert_eq!(
        app.status,
        t!("status.changelist_moved", file = "b.txt", list = "feature").to_string()
    );
    // The selection follows the moved file into its group.
    assert_eq!(
        app.git_panel_rows()[app.git_panel.as_ref().unwrap().selected].path,
        "b.txt"
    );

    // m on c.txt, "New Changelist…": the new list gets the file.
    select(&mut app, "c.txt");
    app.on_key(ch('m'));
    choose(&mut app, &t!("ui.changelist_new_row"));
    answer(&mut app, "docs");
    assert_eq!(app.changelists.list_of("c.txt"), "docs");

    // Grouped: a header before each list's files, the default list first.
    let paths: Vec<String> = app
        .git_panel_rows()
        .iter()
        .map(|r| r.path.clone())
        .collect();
    assert_eq!(paths, ["a.txt", "b.txt", "c.txt"]);
    let lines = app.git_panel_lines();
    assert_eq!(lines.len(), 6);
    assert!(matches!(&lines[2], GitPanelLine::Header { name, count: 1, .. } if name == "feature"));
    let screen = render(&mut app);
    for text in [
        t!(
            "ui.changelist_count",
            list = t!("ui.changelist_default"),
            n = 1
        )
        .to_string(),
        t!("ui.changelist_count", list = "feature", n = 1).to_string(),
        t!("ui.changelist_count", list = "docs", n = 1).to_string(),
    ] {
        assert!(screen.contains(&text), "{text} is drawn:\n{screen}");
    }
    // A click on a header does nothing; one on a file row stages it.
    let r = app.layout.git_panel;
    app.git_panel_mouse(click(r.x + 2, r.y + 2));
    assert_eq!(git(&d, &["diff", "--cached", "--name-only"]).trim(), "");
    app.git_panel_mouse(click(r.x + 2, r.y + 3));
    assert_eq!(
        git(&d, &["diff", "--cached", "--name-only"]).trim(),
        "b.txt"
    );
    git(&d, &["restore", "--staged", "b.txt"]);

    // A restart reads them back from the session, not from git.
    let session = app.session_path.clone().unwrap();
    let mut again =
        App::new(d.clone(), crate::settings::Settings::default()).with_session_path(session);
    again.refresh_git();
    again.run_action("git.changes");
    assert_eq!(again.changelists.list_of("b.txt"), "feature");
    assert_eq!(again.changelists.list_of("c.txt"), "docs");
    assert_eq!(again.changelists.list_of("a.txt"), "");
    assert!(!d.join(".git/changelists").exists());

    // Delete docs: c.txt goes back to the default list.
    again.run_action("git.changelist_delete");
    choose(&mut again, "docs");
    assert_eq!(again.changelists.list_of("c.txt"), "");
    assert!(again.changelists.get("docs").is_none());
}

#[test]
fn committing_a_changelist_stages_only_its_files_and_refuses_a_mixed_index() {
    let d = repo("cl-commit", &[("a.txt", "a\n"), ("b.txt", "b\n")]);
    std::fs::write(d.join("a.txt"), "a2\n").unwrap();
    std::fs::write(d.join("b.txt"), "b2\n").unwrap();
    std::fs::write(d.join("new.txt"), "n\n").unwrap();
    let mut app = app_at(&d);
    app.run_action("git.changes");
    app.on_key(ch('n'));
    answer(&mut app, "feature");
    for f in ["b.txt", "new.txt"] {
        select(&mut app, f);
        app.on_key(ch('m'));
        choose(&mut app, "feature");
    }

    // a.txt (default list) is staged: committing feature would carry it.
    git(&d, &["add", "a.txt"]);
    app.run_action("git.changelist_commit");
    choose(&mut app, "feature");
    let refused = t!(
        "msg.changelist_commit_mixed",
        list = "feature",
        files = "a.txt"
    )
    .to_string();
    assert_eq!(app.status, refused);
    assert!(app.prompt.is_none(), "no commit prompt");
    assert_eq!(
        git(&d, &["diff", "--cached", "--name-only"]).trim(),
        "a.txt"
    );

    // Unstaged again, the list commits alone, under its name.
    git(&d, &["restore", "--staged", "a.txt"]);
    app.run_action("git.changelist_commit");
    choose(&mut app, "feature");
    let prompt = app.prompt.as_ref().expect("the commit prompt");
    assert!(prompt.kind == PromptKind::GitCommit);
    assert_eq!(prompt.input, "feature");
    assert_eq!(
        git(&d, &["diff", "--cached", "--name-only"]).trim(),
        "b.txt\nnew.txt"
    );
    app.on_key(key(KeyCode::Enter));
    assert_eq!(app.status, t!("status.git_committed").to_string());
    assert_eq!(git(&d, &["log", "-1", "--format=%s"]).trim(), "feature");
    assert_eq!(
        git(&d, &["show", "--name-only", "--format=", "HEAD"]).trim(),
        "b.txt\nnew.txt"
    );
    // a.txt is still changed and unstaged; the committed files left the list.
    assert_eq!(git(&d, &["status", "--porcelain"]).trim_end(), " M a.txt");
    assert_eq!(
        app.changelists.get("feature").unwrap().files,
        Vec::<String>::new()
    );

    // Nothing changed in the list: nothing to commit.
    app.run_action("git.changelist_commit");
    choose(&mut app, "feature");
    assert_eq!(
        app.status,
        t!("status.changelist_empty", list = "feature").to_string()
    );
}

#[test]
fn shelving_a_changelist_stashes_only_its_files_and_unshelving_restores_them() {
    let d = repo("cl-shelve", &[("a.txt", "a\n"), ("b.txt", "b\n")]);
    std::fs::write(d.join("a.txt"), "a2\n").unwrap();
    std::fs::write(d.join("b.txt"), "b2\n").unwrap();
    std::fs::write(d.join("new.txt"), "n\n").unwrap();
    let mut app = app_at(&d);
    app.run_action("git.changes");
    app.on_key(ch('n'));
    answer(&mut app, "feature");
    for f in ["b.txt", "new.txt"] {
        select(&mut app, f);
        app.on_key(ch('m'));
        choose(&mut app, "feature");
    }

    // No shelf yet: nothing to unshelve.
    app.run_action("git.changelist_unshelve");
    assert!(app.choice_list.is_none());
    assert_eq!(app.status, t!("status.changelist_no_shelves").to_string());

    app.run_action("git.changelist_shelve");
    choose(&mut app, "feature");
    assert_eq!(
        app.status,
        t!("status.changelist_shelved", list = "feature", n = 2).to_string()
    );
    assert!(
        stashes(&d).contains(": On main: vix changelist: feature"),
        "{}",
        stashes(&d)
    );
    // Only the list's files went: a.txt is still changed, the others are gone.
    assert_eq!(git(&d, &["status", "--porcelain"]).trim_end(), " M a.txt");
    assert_eq!(std::fs::read_to_string(d.join("b.txt")).unwrap(), "b\n");
    assert!(!d.join("new.txt").exists());
    let feature = app.changelists.get("feature").unwrap();
    assert_eq!(feature.shelved, ["b.txt", "new.txt"]);
    assert_eq!(feature.files, Vec::<String>::new());
    // A shelved list cannot be deleted.
    app.run_action("git.changelist_delete");
    choose(&mut app, "feature");
    assert_eq!(
        app.status,
        t!("status.changelist_has_shelf", list = "feature").to_string()
    );

    app.run_action("git.changelist_unshelve");
    choose(&mut app, "feature");
    assert_eq!(
        app.status,
        t!("status.changelist_unshelved", list = "feature").to_string()
    );
    assert_eq!(stashes(&d).trim(), "", "the shelf was popped");
    assert_eq!(std::fs::read_to_string(d.join("b.txt")).unwrap(), "b2\n");
    assert_eq!(std::fs::read_to_string(d.join("new.txt")).unwrap(), "n\n");
    assert_eq!(app.changelists.list_of("b.txt"), "feature");
    assert_eq!(app.changelists.list_of("new.txt"), "feature");
    assert_eq!(
        app.changelists.get("feature").unwrap().shelved,
        Vec::<String>::new()
    );

    // The default list shelves under a fixed message, whatever the UI
    // language: its translated name appears only in the chooser.
    app.run_action("git.changelist_shelve");
    choose(&mut app, &t!("ui.changelist_default"));
    assert!(
        stashes(&d).contains(": On main: vix changelist (default)"),
        "{}",
        stashes(&d)
    );
    let default = t!("ui.changelist_default").to_string();
    assert!(!stashes(&d).contains(&format!(": On main: {default}")));
    assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), "a\n");
    assert_eq!(std::fs::read_to_string(d.join("b.txt")).unwrap(), "b2\n");
    // Unshelve finds it by that fixed message, not by the shown name.
    app.run_action("git.changelist_unshelve");
    choose(&mut app, &t!("ui.changelist_default"));
    assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), "a2\n");
    assert_eq!(stashes(&d).trim(), "");
}

#[test]
fn changelist_actions_outside_a_repository_say_so() {
    let d =
        vix_fileops::user_dirs::temp_dir().join(format!("vix-cl-norepo-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let mut app = app_at(&d);
    for action in [
        "git.changelist_new",
        "git.changelist_move",
        "git.changelist_commit",
        "git.changelist_shelve",
        "git.changelist_unshelve",
        "git.changelist_delete",
    ] {
        app.status.clear();
        app.run_action(action);
        assert_eq!(
            app.status,
            t!("status.git_not_repo").to_string(),
            "{action}"
        );
        assert!(app.prompt.is_none() && app.choice_list.is_none());
    }
    let _ = std::fs::remove_dir_all(&d);
}

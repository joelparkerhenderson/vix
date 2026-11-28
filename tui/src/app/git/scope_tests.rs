//! T800d: the subproject and workspace-folder scopes of Git → Status,
//! Changes, Log and Grep, and of Search in Workspace, against throwaway
//! repositories.

use super::tests::{app_at, app_with, ch, dock_has, git, repo};
use super::*;
use crate::git::PathScope;

/// A two-subproject repository with one change in each and one at the top,
/// the app opened on the first subproject's source file.
fn monorepo(tag: &str) -> (PathBuf, App) {
    let (d, app) = app_with(
        tag,
        &[
            ("services/a/src/x.rs", "fn x() {}\n"),
            ("services/a/Cargo.toml", "[package]\nname = \"a\"\n"),
            ("packages/b/package.json", "{\"name\": \"b\"}\n"),
            ("packages/b/y.js", "y\n"),
            ("top.txt", "t\n"),
        ],
    );
    for f in ["services/a/src/x.rs", "packages/b/y.js", "top.txt"] {
        std::fs::write(d.join(f), "changed\n").unwrap();
    }
    let mut app = app;
    app.refresh_git();
    (d, app)
}

fn panel_paths(app: &App) -> Vec<String> {
    app.git_panel_rows()
        .iter()
        .map(|s| s.path.clone())
        .collect()
}

fn reset_dock(app: &mut App) {
    app.cancel_command();
    app.running_command = None;
    app.bottom_dock.clear();
}

#[test]
fn subproject_changes_list_only_the_subproject_and_f_cycles_the_filter() {
    let (_d, mut app) = monorepo("scope-panel");
    app.run_git_action("git.changes_subproject");
    assert!(app.git_panel.is_some());
    assert_eq!(app.git_panel_scope, PathScope::dir("services/a"));
    assert_eq!(panel_paths(&app), ["services/a/src/x.rs"]);
    // The rest of the cached status is kept, not dropped.
    assert_eq!(app.git_status.len(), 3, "{:?}", app.git_status);

    // At the repository's top level there is no workspace-folder step.
    app.git_panel_key(ch('f'));
    assert_eq!(app.git_panel_scope, PathScope::Repository);
    assert_eq!(panel_paths(&app).len(), 3);
    app.git_panel_key(ch('f'));
    assert_eq!(app.git_panel_scope, PathScope::dir("services/a"));

    // Staging inside the scope re-reads only the scope and keeps the rest.
    app.git_panel_key(ch(' '));
    let rows = app.git_panel_rows();
    assert_eq!(rows.len(), 1);
    assert!(rows[0].is_staged(), "{rows:?}");
    assert_eq!(app.git_status.len(), 3);
    app.git_panel_key(ch('r'));
    assert_eq!(panel_paths(&app), ["services/a/src/x.rs"]);

    // Git → Changes… always opens on the whole repository (the T800 decision).
    app.run_git_action("git.changes");
    assert_eq!(app.git_panel_scope, PathScope::Repository);
    assert_eq!(panel_paths(&app).len(), 3);
}

#[test]
fn subproject_status_log_and_grep_add_the_pathspec() {
    let (_d, mut app) = monorepo("scope-dock");
    for (action, expect) in [
        (
            "git.status_subproject",
            "$ git --no-pager status -- services/a",
        ),
        ("git.log_subproject", "$ git --no-pager log -- services/a"),
        ("git.status_workspace", "$ git --no-pager status -- ."),
    ] {
        reset_dock(&mut app);
        app.run_git_action(action);
        assert!(
            dock_has(&app, expect),
            "{action}: {:?}",
            app.bottom_dock.lines
        );
    }
    reset_dock(&mut app);
    app.run_git_action("git.grep_subproject");
    assert!(
        app.prompt
            .as_ref()
            .is_some_and(|p| p.kind == PromptKind::GitGrep)
    );
    app.prompt = None;
    app.git_grep("needle");
    assert!(
        dock_has(&app, "$ git --no-pager grep -n -e needle -- services/a"),
        "{:?}",
        app.bottom_dock.lines
    );
    // The scope is spent: a plain Git → Grep searches the whole tree again.
    reset_dock(&mut app);
    app.run_git_action("git.grep_subproject");
    app.run_git_action("git.grep");
    app.git_grep("needle");
    assert!(dock_has(&app, "$ git --no-pager grep -n -e needle"));
    reset_dock(&mut app);
}

#[test]
fn subproject_actions_without_a_subproject_say_so() {
    let d = repo("scope-none", &[("top.txt", "t\n")]);
    let mut app = app_at(&d);
    for action in [
        "git.status_subproject",
        "git.changes_subproject",
        "git.log_subproject",
        "git.grep_subproject",
    ] {
        app.status.clear();
        app.run_git_action(action);
        assert_eq!(
            app.status,
            t!("status.project_no_subproject").to_string(),
            "{action}"
        );
        assert!(app.git_panel.is_none() && app.prompt.is_none(), "{action}");
        assert!(app.running_command.is_none(), "{action}");
    }
    app.run_action("search.subproject");
    assert_eq!(app.status, t!("status.project_no_subproject").to_string());
    assert!(app.workspace_search.is_none());
}

#[test]
fn a_workspace_below_the_top_level_can_scope_its_status_to_itself() {
    let d = repo("scope-ws", &[("sub/a.txt", "a\n"), ("other/b.txt", "b\n")]);
    std::fs::write(d.join("sub/a.txt"), "A\n").unwrap();
    std::fs::write(d.join("other/b.txt"), "B\n").unwrap();
    let mut app = app_at(&d.join("sub"));
    // The whole repository by default, the other folder as a `../` row (T650).
    app.run_git_action("git.changes");
    assert_eq!(panel_paths(&app), ["../other/b.txt", "a.txt"]);
    app.git_panel_key(ch('f'));
    assert_eq!(app.git_panel_scope, PathScope::Workspace);
    assert_eq!(panel_paths(&app), ["a.txt"]);
    app.git_panel_key(ch('f'));
    assert_eq!(
        app.git_panel_scope,
        PathScope::Repository,
        "no subproject to cycle to"
    );

    app.run_git_action("git.changes_workspace");
    assert_eq!(app.git_panel_scope, PathScope::Workspace);
    assert_eq!(panel_paths(&app), ["a.txt"]);
    assert_eq!(app.git_status.len(), 2, "the ../ row stays cached");
}

#[test]
fn a_sparse_checkout_scope_lists_no_out_of_cone_paths() {
    let (d, mut app) = monorepo("scope-sparse");
    git(&d, &["stash", "-q"]);
    git(&d, &["sparse-checkout", "set", "--cone", "services/a"]);
    assert!(!d.join("packages/b/y.js").exists(), "out of the cone");
    std::fs::write(d.join("services/a/src/x.rs"), "edited\n").unwrap();
    app.run_git_action("git.changes_subproject");
    assert_eq!(panel_paths(&app), ["services/a/src/x.rs"]);
    app.run_git_action("git.changes");
    assert_eq!(
        panel_paths(&app),
        ["services/a/src/x.rs"],
        "out-of-cone files must not read as deleted"
    );
}

#[test]
fn search_in_subproject_filters_to_the_subproject() {
    let (d, mut app) = monorepo("scope-search");
    std::fs::write(d.join("top.txt"), "fn top\n").unwrap();
    app.run_action("search.subproject");
    let panel = app.workspace_search.as_mut().unwrap();
    assert_eq!(panel.include_path, "^services/a/");
    // The open buffer still reads `fn x() {}`; the other files say `fn` too.
    std::fs::write(d.join("packages/b/y.js"), "fn y\n").unwrap();
    panel.query = "fn".to_string();
    app.run_workspace_search();
    let hits: Vec<String> = app
        .workspace_search
        .as_ref()
        .unwrap()
        .hits
        .iter()
        .map(|h| h.rel.replace('\\', "/"))
        .collect();
    assert_eq!(
        hits,
        ["services/a/src/x.rs"],
        "only the subproject is searched"
    );
}

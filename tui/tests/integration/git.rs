#![allow(
    clippy::cast_possible_truncation,
    clippy::format_collect,
    reason = "tests count and index small fixtures, and build expected text with format! over iterators"
)]
// Shared fixtures/helpers live in `common.rs`; every test here needs a
// handful of them, so a glob import earns its keep over a long explicit list.
#![allow(
    clippy::wildcard_imports,
    reason = "every test needs a handful of the shared helpers in common.rs"
)]

use crate::integration::common::*;

/// A throwaway repo with one committed file, `a.txt`, and an app rooted at
/// it with that file open. The gutter tests used to borrow this checkout's
/// own `Cargo.toml`, which tied them to running inside a git work tree
/// (T792).
fn app_with_a_committed_file(tag: &str) -> (PathBuf, App) {
    let dir = dunce::canonicalize(unique_dir(tag)).unwrap();
    init_git_repo(&dir, "Test");
    fs::write(dir.join("a.txt"), "one\ntwo\n").unwrap();
    commit_all(&dir, "seed");
    let mut app = app_at(&dir);
    app.refresh_git();
    app.open_initial(&dir.join("a.txt"));
    (dir, app)
}

#[test]
fn git_gutter_marks_a_modified_line() {
    let (dir, mut app) = app_with_a_committed_file("gutter-marks");
    app.on_key(key('x')); // modify the first line
    app.refresh_git_gutter();
    let marks = app
        .editor
        .active_tab()
        .unwrap()
        .editor
        .gutter_marks()
        .cloned()
        .unwrap_or_default();
    assert!(!marks.is_empty(), "a modified line is marked in the gutter");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn git_gutter_refresh_skips_recompute_until_the_buffer_revision_changes() {
    // T510: `refresh_git_gutter` is called every redraw, so it must not
    // recompute the diff (and thus repopulate the gutter) when neither the
    // active path nor the buffer's edit revision changed since the last call.
    let (dir, mut app) = app_with_a_committed_file("gutter-cache");
    app.on_key(key('x')); // modify the first line
    app.refresh_git_gutter();
    assert!(
        app.editor
            .active_tab()
            .unwrap()
            .editor
            .gutter_marks()
            .is_some_and(|m| !m.is_empty()),
        "the edit is marked in the gutter"
    );

    // Clear the marks by hand, then refresh again with no intervening edit:
    // a cache hit must leave them cleared rather than recomputing and
    // repopulating them.
    app.editor
        .active_tab_mut()
        .unwrap()
        .editor
        .clear_gutter_marks();
    app.refresh_git_gutter();
    assert!(
        app.editor
            .active_tab()
            .unwrap()
            .editor
            .gutter_marks()
            .is_none(),
        "no new edit since the last refresh, so the cache hit must not repopulate the marks"
    );

    // A further edit bumps the revision, so the next refresh must recompute.
    app.on_key(key('y'));
    app.refresh_git_gutter();
    assert!(
        app.editor
            .active_tab()
            .unwrap()
            .editor
            .gutter_marks()
            .is_some_and(|m| !m.is_empty()),
        "a new edit invalidates the cache, so the gutter is recomputed"
    );
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn git_panel_stages_and_commits() {
    let dir = unique_dir("gitpanel");
    fs::create_dir_all(&dir).unwrap();
    init_git_repo(&dir, "Test");
    fs::write(dir.join("a.txt"), "hello\n").unwrap();

    let mut app = app_at(&dir);
    app.run_action("git.changes");
    assert!(app.git_panel.is_some(), "panel opens in a repo");
    assert_eq!(app.git_status.len(), 1, "one changed (untracked) file");

    // Space stages the selected file.
    app.on_key(keycode(KeyCode::Char(' ')));
    assert!(app.git_status[0].is_staged(), "file is staged");

    // 'c' begins the commit message prompt.
    app.on_key(keycode(KeyCode::Char('c')));
    assert!(app.prompt.is_some(), "commit message prompt opens");
    for ch in "initial".chars() {
        app.on_key(key(ch));
    }
    app.on_key(keycode(KeyCode::Enter));

    app.refresh_git();
    assert!(app.git_status.is_empty(), "after commit the tree is clean");
    fs::remove_dir_all(&dir).ok();
}

/// T577: with nothing staged but a dirty tree, Git → Commit asks (default),
/// stages everything without asking ("always"), or refuses ("never").
#[test]
fn smart_commit_ask_always_and_never() {
    let dir = unique_dir("smartcommit");
    fs::create_dir_all(&dir).unwrap();
    init_git_repo(&dir, "Test");
    fs::write(dir.join("a.txt"), "hello\n").unwrap();
    let mut app = app_at(&dir);
    let press_c = |app: &mut App| {
        app.run_action("git.changes");
        app.on_key(keycode(KeyCode::Char('c')));
    };

    app.settings.smart_commit = "never".to_string();
    press_c(&mut app);
    assert!(
        app.confirm.is_none() && app.prompt.is_none(),
        "never refuses"
    );

    app.settings.smart_commit = "ask".to_string();
    press_c(&mut app);
    assert!(app.confirm.is_some(), "ask shows a confirm");
    assert!(
        app.git_status.iter().all(|f| !f.is_staged()),
        "nothing staged yet"
    );
    app.on_key(keycode(KeyCode::Esc));
    assert!(
        app.confirm.is_none() && app.prompt.is_none(),
        "no declines cleanly"
    );
    assert!(app.git_status.iter().all(|f| !f.is_staged()));

    press_c(&mut app);
    app.on_key(key('y'));
    assert!(
        app.confirm.is_none() && app.prompt.is_some(),
        "yes opens the commit prompt"
    );
    assert!(app.git_status.iter().all(vix::git::FileStatus::is_staged));

    fs::remove_dir_all(&dir).ok();

    // "always" skips the confirm.
    let dir = unique_dir("smartcommit-always");
    fs::create_dir_all(&dir).unwrap();
    init_git_repo(&dir, "Test");
    fs::write(dir.join("a.txt"), "hello\n").unwrap();
    let mut app = app_at(&dir);
    app.settings.smart_commit = "always".to_string();
    press_c(&mut app);
    assert!(app.confirm.is_none() && app.prompt.is_some());
    fs::remove_dir_all(&dir).ok();
}

/// T125: the Git panel's `g` key generates a commit message from the staged
/// diff and opens the commit prompt pre-filled with it -- it only fills the
/// message box, it never commits on its own.
#[cfg(feature = "ai")]
#[test]
fn git_panel_generates_a_commit_message_from_the_staged_diff() {
    let dir = unique_dir("gitpanel-ai-commit");
    fs::create_dir_all(&dir).unwrap();
    init_git_repo(&dir, "Test");
    fs::write(dir.join("a.txt"), "hello\n").unwrap();

    // Deterministic `ai_command`: ignores its input, always prints the same
    // message -- no real assistant needed to exercise the wiring. The reply
    // lives outside the repo so it is not a change of its own, and is printed
    // with `type` under Windows' `cmd.exe`, `cat` elsewhere.
    let reply = unique_dir("gitpanel-ai-commit-reply").join("reply.txt");
    fs::write(&reply, "Add a.txt with a greeting").unwrap();
    let settings = {
        let mut s = Settings::default();
        let print = if cfg!(windows) { "type" } else { "cat" };
        s.ai_command = format!("{print} {}", reply.display());
        s
    };
    let mut app = app_at_with(&dir, settings);

    app.run_action("git.changes");
    assert!(app.git_panel.is_some(), "panel opens in a repo");
    app.on_key(keycode(KeyCode::Char(' '))); // stage the file
    assert!(app.git_status[0].is_staged(), "file is staged");

    app.on_key(keycode(KeyCode::Char('g'))); // generate a commit message
    wait_for_ai_replace(&mut app, |app| app.prompt.is_some());
    let prompt = app
        .prompt
        .as_ref()
        .expect("commit prompt opened with the generated message");
    assert!(matches!(prompt.kind, vix::app::PromptKind::GitCommit));
    assert_eq!(prompt.input, "Add a.txt with a greeting");

    // Generating a message never commits on its own -- the user still has to
    // confirm.
    app.refresh_git();
    assert!(
        !app.git_status.is_empty(),
        "nothing was committed yet, only the prompt was filled"
    );

    app.on_key(keycode(KeyCode::Enter)); // accept the generated message
    app.refresh_git();
    assert!(
        app.git_status.is_empty(),
        "after confirming the generated message, the tree is clean"
    );
    fs::remove_dir_all(&dir).ok();
}

/// T730: with `ai = "off"` the Git panel's `g` key generates nothing -- the AI
/// command never runs and no commit prompt opens.
#[cfg(feature = "ai")]
#[test]
fn git_panel_generates_no_commit_message_with_ai_off() {
    let dir = unique_dir("gitpanel-ai-off");
    fs::create_dir_all(&dir).unwrap();
    init_git_repo(&dir, "Test");
    fs::write(dir.join("a.txt"), "hello\n").unwrap();
    let marker = dir.join("ai-ran");
    let settings = {
        let mut s = Settings::default();
        s.ai = "off".to_string();
        s.ai_command = if cfg!(windows) {
            format!("type nul > {}", marker.display())
        } else {
            format!("touch {}", marker.display())
        };
        s
    };
    let mut app = app_at_with(&dir, settings);

    app.run_action("git.changes");
    app.on_key(keycode(KeyCode::Char(' '))); // stage the file
    app.on_key(keycode(KeyCode::Char('g'))); // would generate a message
    assert!(!app.ai_replace_running(), "no AI request started");
    std::thread::sleep(Duration::from_millis(200));
    app.poll_ai_replace();
    assert!(app.prompt.is_none(), "no commit prompt opened");
    assert!(!marker.exists(), "the AI command never ran");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn git_stash_and_pop_round_trip() {
    let dir = unique_dir("gitstash");
    fs::create_dir_all(&dir).unwrap();
    let dir = dunce::canonicalize(&dir).unwrap();
    init_git_repo(&dir, "Test");
    let run = |args: &[&str]| fixture_git(&dir, args);
    let file = dir.join("a.txt");
    fs::write(&file, "one\n").unwrap();
    run(&["add", "."]);
    run(&["commit", "-q", "-m", "init"]);
    fs::write(&file, "one\ntwo\n").unwrap(); // uncommitted change

    let mut app = app_at(&dir);
    app.refresh_git();
    assert!(app.git_dirty(), "working tree dirty before stash");
    app.run_action("git.stash");
    app.refresh_git();
    assert!(!app.git_dirty(), "clean after stash");
    app.run_action("git.stash_pop");
    app.refresh_git();
    assert!(app.git_dirty(), "change restored after pop");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn git_blame_annotates_the_current_line() {
    let dir = unique_dir("gitblame");
    fs::create_dir_all(&dir).unwrap();
    init_git_repo(&dir, "Ada Lovelace");
    let run = |args: &[&str]| fixture_git(&dir, args);
    let file = dir.join("a.txt");
    fs::write(&file, "one\ntwo\nthree\n").unwrap();
    run(&["add", "."]);
    run(&["commit", "-q", "-m", "seed the file"]);

    let mut app = app_at(&dir);
    app.open_initial(&file);
    // Cursor starts on line 1; blame should attribute it to the seed commit.
    app.run_action("git.blame");
    assert!(
        app.status.contains("Ada Lovelace"),
        "blame names the author: {}",
        app.status
    );
    assert!(
        app.status.contains("seed the file"),
        "blame shows the summary: {}",
        app.status
    );
    assert!(
        app.status.starts_with("L1:"),
        "blame labels the line: {}",
        app.status
    );
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn git_blame_flags_an_uncommitted_line() {
    let dir = unique_dir("gitblameunc");
    fs::create_dir_all(&dir).unwrap();
    init_git_repo(&dir, "Test");
    let run = |args: &[&str]| fixture_git(&dir, args);
    let file = dir.join("a.txt");
    fs::write(&file, "committed\n").unwrap();
    run(&["add", "."]);
    run(&["commit", "-q", "-m", "init"]);
    // A second, uncommitted line on disk.
    fs::write(&file, "committed\nbrand new\n").unwrap();

    let mut app = app_at(&dir);
    app.open_initial(&file);
    app.run_action("cursor_down"); // move to line 2 (the new line)
    app.run_action("git.blame");
    assert!(
        app.status.contains("L2") && app.status.to_lowercase().contains("commit"),
        "uncommitted line is flagged: {}",
        app.status
    );
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn git_browse_log_lists_commits_and_enter_opens_the_diff_tab() {
    let dir = unique_dir("gitlog");
    fs::create_dir_all(&dir).unwrap();
    let dir = dunce::canonicalize(&dir).unwrap();
    init_git_repo(&dir, "Test");
    let run = |args: &[&str]| fixture_git(&dir, args);
    fs::write(dir.join("a.txt"), "one\n").unwrap();
    run(&["add", "."]);
    run(&["commit", "-q", "-m", "first commit"]);
    fs::write(dir.join("a.txt"), "one\ntwo\n").unwrap();
    run(&["commit", "-qa", "-m", "second commit"]);

    let mut app = app_at(&dir);
    let tabs_before = app.editor.tabs.len();
    app.run_action("git.browse_log");
    draw_frame(&mut app, 120, 40);
    draw_frame(&mut app, 50, 16);
    let log = app.git_log.as_ref().expect("log panel opens");
    assert_eq!(log.entries.len(), 2, "both commits are listed");
    assert_eq!(log.entries[0].subject, "second commit", "most recent first");

    app.on_key(keycode(KeyCode::Enter));

    assert!(app.git_log.is_none(), "Enter closes the log panel");
    assert_eq!(
        app.editor.tabs.len(),
        tabs_before + 1,
        "the diff opens in a new tab"
    );
    let tab = app.editor.active_tab().unwrap();
    assert!(tab.read_only, "the diff tab is read-only");
    assert!(
        tab.title().contains("log"),
        "titled with the whole-repo scope: {}",
        tab.title()
    );
    assert!(
        tab.text().contains("+two"),
        "the patch shows the added line: {:?}",
        tab.text()
    );

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn git_file_history_lists_only_commits_touching_the_active_file() {
    let dir = unique_dir("gitfilehistory");
    fs::create_dir_all(&dir).unwrap();
    let dir = dunce::canonicalize(&dir).unwrap();
    init_git_repo(&dir, "Test");
    let run = |args: &[&str]| fixture_git(&dir, args);
    fs::write(dir.join("a.txt"), "a1\n").unwrap();
    run(&["add", "."]);
    run(&["commit", "-q", "-m", "add a"]);
    fs::write(dir.join("b.txt"), "b1\n").unwrap();
    run(&["add", "."]);
    run(&["commit", "-q", "-m", "add b, unrelated to a"]);
    fs::write(dir.join("a.txt"), "a1\na2\n").unwrap();
    run(&["commit", "-qa", "-m", "edit a"]);

    let mut app = app_at(&dir);
    app.open_initial(&dir.join("a.txt"));
    app.run_action("git.file_history");

    let log = app.git_log.as_ref().expect("file history opens");
    assert_eq!(
        log.entries.len(),
        2,
        "only a.txt's own two commits, not the unrelated b.txt one: {:?}",
        log.entries.iter().map(|e| &e.subject).collect::<Vec<_>>()
    );
    assert!(matches!(&log.scope, vix::git::LogScope::File(p) if p == "a.txt"));

    app.on_key(keycode(KeyCode::Enter));
    let tab = app.editor.active_tab().unwrap();
    assert!(
        tab.title().contains("a.txt"),
        "titled with the file scope: {}",
        tab.title()
    );
    assert!(tab.text().contains("+a2"), "{:?}", tab.text());

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn git_open_at_revision_shows_the_files_old_content_read_only() {
    let dir = unique_dir("gitrevision");
    fs::create_dir_all(&dir).unwrap();
    let dir = dunce::canonicalize(&dir).unwrap();
    init_git_repo(&dir, "Test");
    let run = |args: &[&str]| fixture_git(&dir, args);
    let file = dir.join("a.txt");
    fs::write(&file, "old content\n").unwrap();
    run(&["add", "."]);
    run(&["commit", "-q", "-m", "v1"]);
    fs::write(&file, "new content\n").unwrap();
    run(&["commit", "-qa", "-m", "v2"]);

    let mut app = app_at(&dir);
    app.open_initial(&file);
    assert_eq!(app.editor.active_tab().unwrap().text(), "new content\n");

    app.run_action("git.open_at_revision");
    assert!(app.prompt.is_some(), "prompts for a revision");
    for c in "HEAD~1".chars() {
        app.on_key(key(c));
    }
    app.on_key(keycode(KeyCode::Enter));

    let tab = app.editor.active_tab().unwrap();
    assert_eq!(tab.text(), "old content\n", "the file's content at HEAD~1");
    assert!(tab.read_only);
    assert!(
        tab.title().contains("a.txt") && tab.title().contains('@'),
        "titled `a.txt @ <abbrev>`: {}",
        tab.title()
    );

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn git_open_at_revision_with_an_unknown_revision_reports_an_error() {
    let dir = unique_dir("gitrevisionbad");
    fs::create_dir_all(&dir).unwrap();
    let dir = dunce::canonicalize(&dir).unwrap();
    init_git_repo(&dir, "Test");
    let run = |args: &[&str]| fixture_git(&dir, args);
    let file = dir.join("a.txt");
    fs::write(&file, "content\n").unwrap();
    run(&["add", "."]);
    run(&["commit", "-q", "-m", "v1"]);

    let mut app = app_at(&dir);
    app.open_initial(&file);
    let before = app.messages.items.len();
    let tabs_before = app.editor.tabs.len();

    app.run_action("git.open_at_revision");
    for c in "not-a-real-revision".chars() {
        app.on_key(key(c));
    }
    app.on_key(keycode(KeyCode::Enter));

    assert!(app.messages.items.len() > before, "an error was reported");
    assert_eq!(app.editor.tabs.len(), tabs_before, "no tab was opened");

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn refresh_git_populates_branch_when_in_a_repo() {
    let mut app = app_at(Path::new("."));
    app.refresh_git();
    if app.flags.contains(AppFlags::GIT_REPO) {
        assert!(app.git_branch.is_some(), "a repo reports a branch");
    }
    // The dirty flag is always consistent with the cached status list.
    assert_eq!(app.git_dirty(), !app.git_status.is_empty());
}

const TWO_CONFLICTS: &str = "a\n<<<<<<< HEAD\nours1\n=======\ntheirs1\n>>>>>>> branch\nmid\n\
    <<<<<<< HEAD\nours2\n=======\ntheirs2\n>>>>>>> branch\nz\n";

#[test]
#[cfg(feature = "git")]
fn conflict_list_opens_with_every_conflict_in_source_order() {
    let mut app = app_at(Path::new("."));
    buffer_with(&mut app, TWO_CONFLICTS, 0);
    app.run_action("git.conflict_list");
    let list = app.conflict_list.as_ref().expect("the overlay opened");
    assert_eq!(list.len(), 2);
    assert_eq!(list.entries[0].ours, "ours1\n");
    assert_eq!(list.entries[1].ours, "ours2\n");
}

#[test]
fn conflict_list_reports_no_conflict_on_a_clean_buffer() {
    let mut app = app_at(Path::new("."));
    buffer_with(&mut app, "hello world\n", 0);
    app.run_action("git.conflict_list");
    assert!(app.conflict_list.is_none(), "nothing to list");
}

#[test]
#[cfg(feature = "git")]
fn conflict_list_enter_jumps_to_the_selected_conflict_and_closes() {
    let mut app = app_at(Path::new("."));
    buffer_with(&mut app, TWO_CONFLICTS, 0);
    app.run_action("git.conflict_list");
    app.on_key(keycode(KeyCode::Down)); // select the second conflict
    app.on_key(keycode(KeyCode::Enter));
    assert!(app.conflict_list.is_none(), "the overlay closed");
    // The cursor landed on the second conflict's `<<<<<<<` line (1-based
    // line 8 in TWO_CONFLICTS).
    assert_eq!(app.editor.cursor_1based().0, 8);
}

#[test]
#[cfg(feature = "git")]
fn conflict_list_resolve_key_resolves_without_closing_the_overlay() {
    let mut app = app_at(Path::new("."));
    buffer_with(&mut app, TWO_CONFLICTS, 0);
    app.run_action("git.conflict_list");
    app.on_key(key('o')); // keep ours for the first (currently selected) conflict
    let list = app
        .conflict_list
        .as_ref()
        .expect("one conflict remains, so the overlay stays open");
    assert_eq!(list.len(), 1);
    assert_eq!(list.entries[0].ours, "ours2\n");
    let content = app.editor.active_tab().unwrap().editor.get_content();
    assert!(
        content.contains("ours1") && !content.contains("theirs1"),
        "the first conflict resolved to ours: {content}"
    );
}

#[test]
fn conflict_list_resolve_key_closes_the_overlay_once_none_remain() {
    let mut app = app_at(Path::new("."));
    buffer_with(&mut app, TWO_CONFLICTS, 0);
    app.run_action("git.conflict_list");
    app.on_key(key('o'));
    app.on_key(key('t')); // resolve the (now-first) remaining conflict too
    assert!(
        app.conflict_list.is_none(),
        "no conflicts left, overlay closed"
    );
}

#[test]
fn conflict_list_esc_closes_without_changing_the_buffer() {
    let mut app = app_at(Path::new("."));
    buffer_with(&mut app, TWO_CONFLICTS, 0);
    let before = app.editor.active_tab().unwrap().editor.get_content();
    app.run_action("git.conflict_list");
    app.on_key(esc());
    assert!(app.conflict_list.is_none());
    assert_eq!(
        app.editor.active_tab().unwrap().editor.get_content(),
        before
    );
}

#[test]
fn conflict_list_renders_without_panicking() {
    use ratatui::{Terminal, backend::TestBackend};
    let mut app = app_at(Path::new("."));
    buffer_with(&mut app, TWO_CONFLICTS, 0);
    app.run_action("git.conflict_list");
    let mut term = Terminal::new(TestBackend::new(120, 30)).unwrap();
    term.draw(|f| vix::ui::draw(&mut app, f)).unwrap();
    let screen: String = term
        .backend()
        .buffer()
        .content()
        .iter()
        .map(ratatui::buffer::Cell::symbol)
        .collect();
    assert!(screen.contains("ours1"), "a conflict preview is shown");
}

/// T650: a throwaway repo with distinct `f` and `sub/f`, committed, and an
/// App rooted at `sub/` (Vix started in a repository subdirectory).
fn app_in_repo_subdir(tag: &str) -> (PathBuf, App) {
    let dir = unique_dir(tag);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("sub")).unwrap();
    let dir = dunce::canonicalize(&dir).unwrap();
    init_git_repo(&dir, "Ada Lovelace");
    fs::write(dir.join("f"), "root one\nroot two\n").unwrap();
    fs::write(dir.join("sub/f"), "sub one\nsub two\n").unwrap();
    commit_all(&dir, "seed");
    let mut app = app_at(&dir.join("sub"));
    app.refresh_git();
    (dir, app)
}

/// The staged (index) content of `path` in the repo at `dir`.
fn index_content(dir: &Path, path: &str) -> String {
    fixture_git(dir, &["show", &format!(":{path}")])
}

#[test]
fn git_works_when_vix_is_rooted_in_a_repo_subdirectory() {
    let (dir, mut app) = app_in_repo_subdir("gitsubdir");
    assert!(app.flags.contains(AppFlags::GIT_REPO));
    app.open_initial(&dir.join("sub/f"));

    // Gutter: an untouched file has no marks (it used to diff against the
    // root `f`'s HEAD blob); one edit marks exactly one line.
    app.refresh_git_gutter();
    let marks = |app: &App| {
        app.editor
            .active_tab()
            .unwrap()
            .editor
            .gutter_marks()
            .cloned()
            .unwrap_or_default()
    };
    assert!(marks(&app).is_empty(), "unchanged file: {:?}", marks(&app));
    app.on_key(key('x'));
    app.refresh_git_gutter();
    assert_eq!(marks(&app).len(), 1, "one edited line: {:?}", marks(&app));

    // Stage Hunk writes `sub/f`'s index entry and leaves the root `f`'s alone.
    app.run_action("git.stage_hunk");
    assert_eq!(index_content(&dir, "sub/f"), "xsub one\nsub two\n");
    assert_eq!(index_content(&dir, "f"), "root one\nroot two\n");

    // Blame names the subdirectory file's commit. Line 1 now holds the
    // unsaved edit, which blames as "not committed yet" (T657), so ask about
    // the untouched line 2.
    app.on_key(keycode(KeyCode::Down));
    app.run_action("git.blame");
    assert!(app.status.contains("Ada Lovelace"), "{}", app.status);

    // The status rows are relative to the root, so the explorer badge and
    // the panel agree on the file.
    assert!(app.git_change_for(&dir.join("sub/f")).is_some());
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn git_panel_stage_selected_works_from_a_repo_subdirectory() {
    let (dir, mut app) = app_in_repo_subdir("gitsubpanel");
    fs::write(dir.join("sub/f"), "sub changed\n").unwrap();
    fs::write(dir.join("f"), "root changed\n").unwrap();
    app.run_action("git.changes");
    let paths: Vec<&str> = app.git_status.iter().map(|s| s.path.as_str()).collect();
    assert_eq!(paths, ["../f", "f"], "paths relative to the Vix root");
    // Stage both rows ('s'), moving down between them.
    app.on_key(keycode(KeyCode::Char('s')));
    app.on_key(keycode(KeyCode::Down));
    app.on_key(keycode(KeyCode::Char('s')));
    assert!(
        app.git_status.iter().all(vix::git::FileStatus::is_staged),
        "both staged: {:?} (messages: {:?})",
        app.git_status,
        app.status
    );
    assert_eq!(index_content(&dir, "sub/f"), "sub changed\n");
    assert_eq!(index_content(&dir, "f"), "root changed\n");
    fs::remove_dir_all(&dir).ok();
}

/// T657: the Git panel opens a file's changes as a diff on Enter, and `d`
/// discards them after a confirmation; `git.diff_index` diffs against the
/// staged copy; an untracked file is never deleted by Discard.
#[test]
fn git_panel_opens_and_discards_changes() {
    let dir = unique_dir("gitpanel-open-changes");
    fs::create_dir_all(&dir).unwrap();
    let dir = dunce::canonicalize(&dir).unwrap();
    init_git_repo(&dir, "Test");
    fs::write(dir.join("a.txt"), "one\ntwo\n").unwrap();
    commit_all(&dir, "seed");
    fs::write(dir.join("a.txt"), "one\nTWO\n").unwrap();
    let mut app = app_at(&dir);
    app.run_action("git.changes");
    app.on_key(keycode(KeyCode::Enter));
    draw_frame(&mut app, 120, 40);
    draw_frame(&mut app, 50, 16);
    let view = app.diff_view.take().expect("Enter opens the diff");
    assert!(view.title.contains("HEAD") && view.title.contains("a.txt"));

    // Nothing is staged, so the active file also differs from the index.
    app.open_initial(&dir.join("a.txt"));
    app.run_action("git.diff_index");
    let view = app.diff_view.take().expect("git.diff_index opens the diff");
    assert!(view.title.contains("Staged"));
    app.git_panel = Some(vix::app::GitPanel { selected: 0 });
    app.on_key(key('d'));
    assert_eq!(
        app.confirm.as_ref().map(|c| c.kind),
        Some(vix::app::ConfirmKind::GitDiscard)
    );
    app.on_key(key('y'));
    assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "one\ntwo\n");

    // Untracked: refused, file kept.
    fs::write(dir.join("new.txt"), "x\n").unwrap();
    app.run_action("git.changes");
    let idx = app
        .git_status
        .iter()
        .position(|s| s.path == "new.txt")
        .expect("listed");
    app.git_panel = Some(vix::app::GitPanel { selected: idx });
    app.on_key(key('d'));
    assert!(app.confirm.is_none(), "no confirm for an untracked file");
    assert!(dir.join("new.txt").exists());
    fs::remove_dir_all(&dir).ok();
}

/// T657: inline/line blame follows unsaved edits rather than the copy on disk.
#[test]
fn blame_follows_unsaved_edits() {
    let dir = unique_dir("blame-unsaved");
    fs::create_dir_all(&dir).unwrap();
    let dir = dunce::canonicalize(&dir).unwrap();
    init_git_repo(&dir, "Test");
    fs::write(dir.join("a.txt"), "one\ntwo\n").unwrap();
    commit_all(&dir, "seed");
    let mut app = app_at(&dir);
    app.open_initial(&dir.join("a.txt"));
    // Insert a new first line without saving; the cursor stays on it.
    type_str(&mut app, "inserted\n");
    app.on_key(keycode(KeyCode::Up));
    app.run_action("git.blame");
    assert!(
        !app.status.contains("seed"),
        "line 1 is the unsaved line, not the committed one: {}",
        app.status
    );
    app.on_key(keycode(KeyCode::Down));
    app.run_action("git.blame");
    assert!(
        app.status.contains("seed"),
        "line 2 is the committed first line: {}",
        app.status
    );
    fs::remove_dir_all(&dir).ok();
}

/// T681: a throwaway repo with a merge, for the Git graph tests. `main` ends
/// at the merge commit, `topic` at "side".
fn graph_repo(tag: &str) -> PathBuf {
    let dir = unique_dir(tag);
    fs::create_dir_all(&dir).unwrap();
    let dir = dunce::canonicalize(&dir).unwrap();
    init_git_repo(&dir, "Test");
    let run = |args: &[&str]| fixture_git(&dir, args);
    fs::write(dir.join("a.txt"), "a\n").unwrap();
    run(&["add", "."]);
    run(&["commit", "-q", "-m", "base"]);
    run(&["switch", "-q", "-c", "topic"]);
    fs::write(dir.join("side.txt"), "side\n").unwrap();
    run(&["add", "."]);
    run(&["commit", "-q", "-m", "side"]);
    run(&["switch", "-q", "-"]);
    fs::write(dir.join("a.txt"), "a\nmain\n").unwrap();
    run(&["commit", "-qa", "-m", "mainline"]);
    run(&["merge", "-q", "--no-ff", "-m", "merge topic", "topic"]);
    dir
}

#[test]
fn git_graph_lists_lanes_searches_filters_and_opens_the_diff_tab() {
    let dir = graph_repo("gitgraph");
    let mut app = app_at(&dir);
    app.run_action("git.graph");
    draw_frame(&mut app, 120, 40);
    draw_frame(&mut app, 50, 16);
    let g = app.git_graph.as_ref().expect("graph panel opens");
    assert_eq!(g.commits.len(), 4);
    assert_eq!(g.commits[0].subject, "merge topic");
    assert_eq!(g.commits[0].parents.len(), 2, "the merge has two parents");
    assert!(g.graph_width() >= 2, "the merge needs a second lane");

    // Typing searches (hides rows; Backspace restores them).
    type_str(&mut app, "side");
    assert_eq!(app.git_graph.as_ref().unwrap().len(), 1);
    for _ in 0..4 {
        app.on_key(keycode(KeyCode::Backspace));
    }
    assert_eq!(app.git_graph.as_ref().unwrap().len(), 4);

    // Tab limits the graph to one ref; cycling all the way round restores it.
    app.on_key(keycode(KeyCode::Tab));
    let g = app.git_graph.as_ref().unwrap();
    assert!(g.reference.is_some(), "a ref filter is active");
    let refs = g.refs.len();
    for _ in 0..refs {
        app.on_key(keycode(KeyCode::Tab));
    }
    let g = app.git_graph.as_ref().unwrap();
    assert!(g.reference.is_none() && g.commits.len() == 4);

    // Enter opens the highlighted commit as a read-only `git show` tab.
    let tabs_before = app.editor.tabs.len();
    app.on_key(keycode(KeyCode::Enter));
    assert!(app.git_graph.is_none(), "Enter closes the graph");
    assert_eq!(app.editor.tabs.len(), tabs_before + 1);
    let tab = app.editor.active_tab().unwrap();
    assert!(tab.read_only && tab.title().contains("graph"));
    assert!(tab.text().contains("merge topic"));

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn git_graph_checkout_branch_and_cherry_pick_confirm_before_acting() {
    let dir = graph_repo("gitgraphact");
    let head = |dir: &Path| {
        fixture_git(dir, &["rev-parse", "--abbrev-ref", "HEAD"])
            .trim()
            .to_string()
    };
    let mut app = app_at(&dir);
    app.run_action("git.graph");

    // Search for the topic tip, then Ctrl+O: nothing happens until `y`.
    type_str(&mut app, "side");
    app.on_key(ctrl('o'));
    assert_eq!(head(&dir), "main", "checkout waits for confirmation");
    app.on_key(key('n'));
    assert_eq!(head(&dir), "main", "n cancels");
    app.on_key(ctrl('o'));
    app.on_key(key('y'));
    assert_eq!(
        head(&dir),
        "topic",
        "y checks out the commit's local branch"
    );

    // Ctrl+B asks for a name, then branches at the highlighted commit.
    app.on_key(ctrl('b'));
    type_str(&mut app, "from-side");
    app.on_key(keycode(KeyCode::Enter));
    assert_eq!(head(&dir), "from-side");

    // Cherry-pick the mainline commit (confirmed), then Ctrl+Y copies a hash.
    for _ in 0..4 {
        app.on_key(keycode(KeyCode::Backspace));
    }
    type_str(&mut app, "mainline");
    app.on_key(ctrl('p'));
    app.on_key(key('y'));
    let a = fs::read_to_string(dir.join("a.txt")).unwrap();
    assert!(a.contains("main"), "the picked change landed: {a:?}");
    app.on_key(ctrl('y'));
    assert!(app.status.contains("Copied"), "{}", app.status);

    app.on_key(keycode(KeyCode::Esc));
    assert!(app.git_graph.is_none());
    fs::remove_dir_all(&dir).ok();
}

/// A one-commit repository under `<unique>/repo`; its local config carries
/// the identity and turns signing off (see [`init_git_repo`]), so the app's
/// own git calls need no global setup.
pub(crate) fn t634_repo(name: &str) -> PathBuf {
    let base = unique_dir(name);
    let dir = base.join("repo");
    fs::create_dir_all(&dir).unwrap();
    let dir = dunce::canonicalize(&dir).unwrap();
    init_git_repo(&dir, "Vix Test");
    fs::write(dir.join("a.txt"), "one\n").unwrap();
    commit_all(&dir, "init");
    dir
}

/// T634: Git → Stash List… shows, applies, pops and drops stashes, and a
/// drop asks first.
#[test]
fn git_stash_list_chooser_shows_pops_and_drops_after_confirming() {
    let dir = t634_repo("t634stash");
    let file = dir.join("a.txt");
    let mut app = app_at(&dir);
    app.refresh_git();
    fs::write(&file, "one\ntwo\n").unwrap();
    app.run_action("git.stash");
    fs::write(&file, "one\nthree\n").unwrap();
    app.run_action("git.stash");

    app.run_action("git.stash_list");
    draw_frame(&mut app, 120, 40);
    draw_frame(&mut app, 50, 16);
    assert_eq!(app.chooser.stash().unwrap().entries.len(), 2);

    // `d` asks; `n` keeps the stash and brings the chooser back.
    app.on_key(key('d'));
    assert!(app.chooser.stash().is_none());
    assert_eq!(
        app.confirm.as_ref().map(|c| c.kind),
        Some(vix::app::ConfirmKind::GitStashDrop)
    );
    app.on_key(key('n'));
    assert!(app.confirm.is_none());
    assert_eq!(app.chooser.stash().unwrap().entries.len(), 2);

    // `d` then `y` drops the newest ("three").
    app.on_key(key('d'));
    app.on_key(key('y'));
    assert_eq!(app.chooser.stash().unwrap().entries.len(), 1);

    // `a` applies the remaining one and keeps it.
    app.on_key(key('a'));
    assert!(app.chooser.stash().is_none());
    assert_eq!(fs::read_to_string(&file).unwrap(), "one\ntwo\n");
    fixture_git(&dir, &["checkout", "--", "a.txt"]);

    // Enter shows its diff in a read-only tab.
    app.run_action("git.stash_list");
    app.on_key(keycode(KeyCode::Enter));
    assert!(app.chooser.stash().is_none());
    let tab = app.editor.active_tab().unwrap();
    assert_eq!(tab.path.as_deref(), Some(Path::new("stash@{0}")));
    assert!(tab.text().contains("+two"));

    // `p` pops it: the tree has "two" again and the list is empty, so the
    // chooser closes.
    app.run_action("git.stash_list");
    app.on_key(key('p'));
    assert!(app.chooser.stash().is_none());
    assert_eq!(fs::read_to_string(&file).unwrap(), "one\ntwo\n");

    // No stashes: the chooser doesn't open.
    app.run_action("git.stash_list");
    assert!(app.chooser.stash().is_none());
    fs::remove_dir_all(dir.parent().unwrap()).ok();
}

/// T634: Git → Worktree adds, lists, switches to, and (after confirming)
/// removes a worktree.
#[test]
fn git_worktree_add_list_switch_and_remove() {
    let dir = t634_repo("t634wt");
    let mut app = app_at(&dir);
    app.refresh_git();

    app.run_action("git.worktree_add");
    assert!(app.prompt.is_some());
    for ch in "../wt-one".chars() {
        app.on_key(key(ch));
    }
    app.on_key(keycode(KeyCode::Enter));
    let wt = dir.parent().unwrap().join("wt-one");
    assert!(wt.join("a.txt").is_file(), "{}", app.status);

    app.run_action("git.worktree_list");
    draw_frame(&mut app, 120, 40);
    draw_frame(&mut app, 50, 16);
    let c = app.chooser.worktree().unwrap();
    assert_eq!(c.worktrees.len(), 2);
    assert_eq!(c.selected, 0, "the current worktree is highlighted");
    assert_eq!(c.worktrees[1].branch(), Some("wt-one"));

    // The main worktree can't be removed.
    app.on_key(key('d'));
    assert!(app.confirm.is_none());

    // Remove mode: Enter asks, `y` removes, and the list comes back.
    app.chooser = None;
    app.run_action("git.worktree_remove");
    app.on_key(keycode(KeyCode::Down));
    app.on_key(keycode(KeyCode::Enter));
    assert_eq!(
        app.confirm.as_ref().map(|c| c.kind),
        Some(vix::app::ConfirmKind::GitWorktreeRemove)
    );
    app.on_key(key('y'));
    assert!(!wt.exists());
    assert_eq!(app.chooser.worktree().unwrap().worktrees.len(), 1);
    app.chooser = None;

    // Add another and switch to it through the project-switch path.
    app.run_action("git.worktree_add");
    for ch in "../wt-two".chars() {
        app.on_key(key(ch));
    }
    app.on_key(keycode(KeyCode::Enter));
    app.run_action("git.worktree_list");
    app.on_key(keycode(KeyCode::Down));
    app.on_key(keycode(KeyCode::Enter));
    assert!(app.chooser.worktree().is_none());
    let two = dunce::canonicalize(dir.parent().unwrap().join("wt-two")).unwrap();
    assert_eq!(dunce::canonicalize(&app.root).unwrap(), two);
    fs::remove_dir_all(dir.parent().unwrap()).ok();
}

/// T664: the change gutter's base is a setting; unknown values normalize to
/// `head`, and the default is `head`.
#[test]
fn gutter_base_setting_defaults_to_head_and_normalizes() {
    let mut app = app_at(Path::new("."));
    assert_eq!(app.settings.git_gutter_base, "head");
    app.set_gutter_base("index");
    assert_eq!(app.settings.git_gutter_base, "index");
    app.set_gutter_base("branch:dev");
    assert_eq!(app.settings.git_gutter_base, "branch:dev");
    app.set_gutter_base("nonsense");
    assert_eq!(app.settings.git_gutter_base, "head");
}

/// T664 (resolving T657's staged-hunk marking): after Stage Hunk the gutter
/// still marks the hunk against `head` but not against `index`; against
/// `disk` it marks only unsaved edits; against a branch it marks the whole
/// difference from that branch. The chooser action lists every base.
#[test]
fn gutter_base_changes_what_the_gutter_marks() {
    let (dir, mut app) = app_in_repo_subdir("gutterbase");
    app.open_initial(&dir.join("sub/f"));
    let marks = |app: &App| {
        app.editor
            .active_tab()
            .unwrap()
            .editor
            .gutter_marks()
            .map_or(0, Vec::len)
    };
    app.on_key(key('x'));
    app.refresh_git_gutter();
    assert_eq!(marks(&app), 1, "edit is marked against head");

    app.run_action("git.stage_hunk");
    app.refresh_git_gutter();
    assert_eq!(marks(&app), 1, "head still marks the staged hunk");
    app.set_gutter_base("index");
    app.refresh_git_gutter();
    assert_eq!(marks(&app), 0, "index no longer marks the staged hunk");

    // Disk: the edit is unsaved, so it is marked; after saving it is not.
    app.set_gutter_base("disk");
    app.refresh_git_gutter();
    assert_eq!(marks(&app), 1, "disk marks the unsaved edit");
    app.run_action("file.save");
    app.refresh_git_gutter();
    assert_eq!(marks(&app), 0, "saved edit is no longer a difference");

    // Branch: a branch cut before the edit differs by that edit.
    fixture_git(&dir, &["branch", "base-branch", "HEAD"]);
    app.set_gutter_base("branch:base-branch");
    app.refresh_git_gutter();
    assert_eq!(marks(&app), 1, "branch base marks the uncommitted edit");

    // The chooser lists head, index, disk and the branches, preselecting the
    // current base; choosing a row applies it.
    app.run_action("git.gutter_base");
    draw_frame(&mut app, 120, 40);
    draw_frame(&mut app, 50, 16);
    let c = app.chooser.branch().expect("chooser opens");
    assert!(c.gutter);
    assert_eq!(&c.branches[..3], ["head", "index", "disk"]);
    assert_eq!(c.branches[c.selected], "branch:base-branch");
    app.on_key(keycode(KeyCode::Up));
    app.on_key(keycode(KeyCode::Enter));
    assert!(app.chooser.branch().is_none());
    assert_ne!(app.settings.git_gutter_base, "branch:base-branch");
    fs::remove_dir_all(&dir).ok();
}

const REVIEW_DIFF: &str = "diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1,3 +1,3 @@\n keep\n-old\n+new\n tail\n@@ -10,1 +10,2 @@\n ctx\n+more\n";

fn type_text(app: &mut App, text: &str) {
    for ch in text.chars() {
        app.on_key(key(ch));
    }
}

/// T665: a range opens as one read-only multi-file buffer; a comment on a
/// diff line is saved under `.vix/review/`, shows under the line, exports as
/// Markdown, and comes back when the same range is reviewed again.
#[test]
fn review_comments_save_export_and_reload() {
    let dir = unique_dir("review-comments");
    let _ = fs::remove_dir_all(dir.join(".vix"));
    let mut app = app_at(&dir);
    app.open_review_from_diff("main..feat", REVIEW_DIFF);
    let tab = app.editor.active_tab().unwrap();
    assert_eq!(tab.path.as_deref(), Some(Path::new("review main..feat")));
    assert!(tab.read_only);
    assert!(tab.text().contains("=== src/a.rs"));

    // Not on a diff line: refused with a status, no prompt.
    app.editor.goto(1, None, app.layout.editor);
    app.run_action("git.review_comment");
    assert!(app.prompt.is_none());

    // Row 7 (1-based) is the `+new` line.
    app.editor.goto(7, None, app.layout.editor);
    app.run_action("git.review_comment");
    assert!(matches!(
        app.prompt.as_ref().map(|p| p.kind),
        Some(PromptKind::GitReviewComment)
    ));
    type_text(&mut app, "why rename?");
    app.on_key(keycode(KeyCode::Enter));
    let state = app.review.as_ref().unwrap();
    assert_eq!(state.review.comments.len(), 1);
    assert_eq!(state.review.comments[0].line, 2);
    assert_eq!(state.review.comments[0].code, "new");
    assert!(
        app.editor
            .active_tab()
            .unwrap()
            .text()
            .contains("    >> why rename?")
    );
    let json = fs::read_to_string(dir.join(format!(
        ".vix/review/{}.json",
        vix_review::store_name("main..feat")
    )))
    .unwrap();
    assert!(json.contains("why rename?"));

    app.run_action("git.review_export");
    let md = fs::read_to_string(dir.join(format!(
        ".vix/review/{}.md",
        vix_review::store_name("main..feat")
    )))
    .unwrap();
    assert!(md.contains("## `src/a.rs`") && md.contains("- **Line 2**: why rename?"));

    // Reviewing the same range in a fresh session reloads the comment.
    let mut again = app_at(&dir);
    again.open_review_from_diff("main..feat", REVIEW_DIFF);
    assert_eq!(again.review.as_ref().unwrap().review.comments.len(), 1);
    assert!(
        again
            .editor
            .active_tab()
            .unwrap()
            .text()
            .contains(">> why rename?")
    );

    // Commenting again with empty text removes it from the buffer and file.
    again.editor.goto(7, None, again.layout.editor);
    again.run_action("git.review_comment");
    assert_eq!(again.prompt.as_ref().unwrap().input, "why rename?");
    for _ in 0.."why rename?".len() {
        again.on_key(keycode(KeyCode::Backspace));
    }
    again.on_key(keycode(KeyCode::Enter));
    assert_eq!(again.review.as_ref().unwrap().review.comments.len(), 0);
    assert!(!again.editor.active_tab().unwrap().text().contains(">>"));
    fs::remove_dir_all(&dir).ok();
}

/// T665: next/prev hunk move between hunk headers and wrap; outside a review
/// tab the actions only report that.
#[test]
fn review_hunk_navigation_wraps_and_needs_a_review_tab() {
    let dir = unique_dir("review-nav");
    let mut app = app_at(&dir);
    app.run_action("git.review_next");
    assert!(app.review.is_none());
    app.open_review_from_diff("a..b", REVIEW_DIFF);
    app.editor.goto(1, None, app.layout.editor);
    app.run_action("git.review_next");
    assert_eq!(app.editor.cursor_line(), 3);
    app.run_action("git.review_next");
    assert_eq!(app.editor.cursor_line(), 8);
    app.run_action("git.review_next");
    assert_eq!(app.editor.cursor_line(), 3, "wraps to the first hunk");
    app.run_action("git.review_prev");
    assert_eq!(app.editor.cursor_line(), 8, "wraps to the last hunk");
    // An empty diff opens nothing.
    let before = app.editor.tabs.len();
    app.open_review_from_diff("x..y", "");
    assert_eq!(app.editor.tabs.len(), before);
    fs::remove_dir_all(&dir).ok();
}

/// T665: `git.review` asks for a range and reviews what git reports for it,
/// both for an `a..b` range and for a single commit.
#[test]
fn review_range_and_single_commit_use_real_git_diffs() {
    let dir = dunce::canonicalize(unique_dir("review-git")).unwrap();
    init_git_repo(&dir, "Ada Lovelace");
    let git = |args: &[&str]| fixture_git(&dir, args);
    fs::write(dir.join("f"), "one\ntwo\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "seed"]);
    fs::write(dir.join("f"), "one\nTWO\n").unwrap();
    git(&["commit", "-q", "-am", "change"]);
    let mut app = app_at(&dir);
    app.refresh_git();
    for range in ["HEAD~1..HEAD", "HEAD"] {
        app.run_action("git.review");
        assert!(matches!(
            app.prompt.as_ref().map(|p| p.kind),
            Some(PromptKind::GitReview)
        ));
        type_text(&mut app, range);
        app.on_key(keycode(KeyCode::Enter));
        let state = app.review.as_ref().unwrap();
        assert_eq!(state.review.range, range);
        assert_eq!(state.review.files[0].path, "f");
        assert!(app.editor.active_tab().unwrap().text().contains("+TWO"));
    }
    fs::remove_dir_all(&dir).ok();
}

/// Open `range` through **Git → Review Range…** in `app`.
fn t820_review(app: &mut App, range: &str) {
    app.run_action("git.review");
    type_text(app, range);
    app.on_key(keycode(KeyCode::Enter));
    assert_eq!(app.review.as_ref().unwrap().review.range, range);
}

/// Comment `text` on the review row that reads `row_text`.
fn t820_comment(app: &mut App, row_text: &str, text: &str) {
    let tab = app.editor.active_tab().unwrap().text();
    let row = tab.lines().position(|l| l == row_text).unwrap();
    app.editor.goto(row + 1, None, app.layout.editor);
    app.run_action("git.review_comment");
    type_text(app, text);
    app.on_key(keycode(KeyCode::Enter));
}

/// T820: two ranges whose names sanitize alike keep their own comments
/// through close, reopen and export; and when the branch moves on, a comment
/// follows its line, while one whose line changed is kept as outdated, with
/// the code it was written on, at the top of the review and in the export.
#[test]
fn review_comments_stay_with_their_range_and_revision() {
    let dir = dunce::canonicalize(unique_dir("review-t820")).unwrap();
    let _ = fs::remove_dir_all(dir.join(".vix"));
    init_git_repo(&dir, "Ada Lovelace");
    let git = |args: &[&str]| fixture_git(&dir, args);
    fs::write(dir.join("f"), "one\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "seed"]);
    git(&["checkout", "-q", "-b", "feature/api"]);
    fs::write(dir.join("f"), "one\nalpha\nbeta\ngamma\n").unwrap();
    git(&["commit", "-q", "-am", "api"]);
    git(&["checkout", "-q", "-b", "feature_api", "main"]);
    fs::write(dir.join("f"), "one\nzeta\n").unwrap();
    git(&["commit", "-q", "-am", "underscore"]);

    let mut app = app_at(&dir);
    app.refresh_git();
    t820_review(&mut app, "main..feature/api");
    t820_comment(&mut app, "+beta", "beta note");
    t820_comment(&mut app, "+gamma", "gamma note");
    app.run_action("git.review_export");
    t820_review(&mut app, "main..feature_api");
    t820_comment(&mut app, "+zeta", "zeta note");
    app.run_action("git.review_export");

    let md = |range: &str| {
        fs::read_to_string(dir.join(format!(".vix/review/{}.md", vix_review::store_name(range))))
            .unwrap()
    };
    let (slash, under) = (md("main..feature/api"), md("main..feature_api"));
    assert!(
        slash.contains("beta note") && !slash.contains("zeta note"),
        "{slash}"
    );
    assert!(
        under.contains("zeta note") && !under.contains("beta note"),
        "{under}"
    );

    // A fresh session: each range reloads only its own comments.
    let mut again = app_at(&dir);
    again.refresh_git();
    t820_review(&mut again, "main..feature_api");
    let text = again.editor.active_tab().unwrap().text();
    assert!(text.contains(">> zeta note") && !text.contains("beta note"));
    t820_review(&mut again, "main..feature/api");
    let state = again.review.as_ref().unwrap();
    assert_eq!(state.review.comments.len(), 2);
    assert_eq!(state.review.outdated_count(), 0);
    let first = state.review.revision().unwrap().to_string();

    // The branch moves on: two lines above, and gamma changes.
    git(&["checkout", "-q", "feature/api"]);
    fs::write(dir.join("f"), "one\nnew0\nnew1\nalpha\nbeta\nGAMMA\n").unwrap();
    git(&["commit", "-q", "-am", "advance"]);
    let mut later = app_at(&dir);
    later.refresh_git();
    t820_review(&mut later, "main..feature/api");
    let state = later.review.as_ref().unwrap();
    assert_ne!(state.review.revision(), Some(first.as_str()));
    assert_eq!(state.review.outdated_count(), 1);
    assert!(later.status.contains('1'), "{}", later.status);
    let text = later.editor.active_tab().unwrap().text();
    let lines: Vec<&str> = text.lines().collect();
    // beta's comment followed it to line 5; gamma's is listed under the title
    // with the code it was written on.
    assert!(text.contains("+beta\n    >> beta note\n"), "{text}");
    assert_eq!(lines[1], "    >> (outdated) f:4: gamma note");
    assert!(lines[2..5].contains(&"       | +gamma"), "{text}");
    assert!(!text.contains("+GAMMA\n    >>"));
    later.run_action("git.review_export");
    let out = md("main..feature/api");
    assert!(out.contains("- **Line 5**: beta note"), "{out}");
    assert!(
        out.contains(&format!(
            "- **Line 4, outdated, written on `{first}`**: gamma note"
        )),
        "{out}"
    );
    assert!(out.contains("  +beta\n  +gamma\n"), "{out}");

    // The outdated comment can still be edited from its row.
    later.editor.goto(2, None, later.layout.editor);
    later.run_action("git.review_comment");
    assert_eq!(later.prompt.as_ref().unwrap().input, "gamma note");
    type_text(&mut later, "!");
    later.on_key(keycode(KeyCode::Enter));
    assert!(
        later
            .editor
            .active_tab()
            .unwrap()
            .text()
            .contains("(outdated) f:4: gamma note!")
    );
    fs::remove_dir_all(&dir).ok();
}

/// The subjects of `dir`'s commits, newest first (T633).
fn t633_subjects(dir: &Path) -> Vec<String> {
    fixture_git(dir, &["log", "--format=%s"])
        .lines()
        .map(str::to_string)
        .collect()
}

/// T633: Git → Rebase → Interactive Rebase… lists the commits after the
/// base; `s` squashes, Alt+↑ reorders, `r` rewords through a prompt, and
/// Enter runs the rebase. A leading squash is refused before git runs.
#[test]
fn git_interactive_rebase_squashes_reorders_and_rewords() {
    let dir = t634_repo("t633rebase");
    for (file, subject) in [
        ("one.txt", "one"),
        ("two.txt", "two"),
        ("three.txt", "three"),
    ] {
        fs::write(dir.join(file), subject).unwrap();
        fixture_git(&dir, &["add", file]);
        fixture_git(&dir, &["commit", "-q", "-m", subject]);
    }
    let mut app = app_at(&dir);
    app.refresh_git();

    app.run_action("git.rebase_interactive");
    type_str(&mut app, "HEAD~3");
    app.on_key(keycode(KeyCode::Enter));
    draw_frame(&mut app, 120, 40);
    draw_frame(&mut app, 50, 16);
    let todo = app.git_rebase.as_ref().expect("the todo overlay opens");
    let subjects: Vec<&str> = todo.commits.iter().map(|c| c.subject.as_str()).collect();
    assert_eq!(subjects, ["one", "two", "three"]);

    // A squash on the first row has nothing to meld into: refused.
    app.on_key(key('s'));
    app.on_key(keycode(KeyCode::Enter));
    assert!(app.git_rebase.is_some(), "the overlay stays open");
    assert_eq!(t633_subjects(&dir).len(), 4, "git never ran");
    app.on_key(key('p'));

    // three, one, two: move `three` up twice, reword it, squash `two`.
    app.on_key(keycode(KeyCode::Down));
    app.on_key(keycode(KeyCode::Down));
    app.on_key(alt(KeyCode::Up));
    app.on_key(alt(KeyCode::Up));
    app.on_key(key('r'));
    assert!(app.prompt.is_some(), "r prompts for the new message");
    for _ in 0.."three".len() {
        app.on_key(keycode(KeyCode::Backspace));
    }
    type_str(&mut app, "third");
    app.on_key(keycode(KeyCode::Enter));
    assert!(app.prompt.is_none());
    let todo = app.git_rebase.as_ref().unwrap();
    assert_eq!(todo.commits[0].message.as_deref(), Some("third"));
    app.on_key(keycode(KeyCode::Down));
    app.on_key(keycode(KeyCode::Down));
    app.on_key(key('s'));
    app.on_key(keycode(KeyCode::Enter));
    assert!(app.git_rebase.is_none());
    assert_eq!(t633_subjects(&dir), ["one", "third", "init"]);
    assert!(
        dir.join("two.txt").is_file(),
        "the squash kept two's change"
    );

    // Nothing stopped, so Continue and Abort just say so.
    app.run_action("git.rebase_continue");
    app.run_action("git.rebase_abort");
    assert_eq!(t633_subjects(&dir), ["one", "third", "init"]);
    fs::remove_dir_all(dir.parent().unwrap()).ok();
}

/// T633: `edit` stops the rebase; Continue finishes it, and Abort undoes
/// another; Git → Rebase → Cherry-Pick… opens Browse Log, where `c` picks.
#[test]
fn git_rebase_edit_continue_abort_and_cherry_pick() {
    let dir = t634_repo("t633edit");
    for (file, subject) in [("one.txt", "one"), ("two.txt", "two")] {
        fs::write(dir.join(file), subject).unwrap();
        fixture_git(&dir, &["add", file]);
        fixture_git(&dir, &["commit", "-q", "-m", subject]);
    }
    let mut app = app_at(&dir);
    app.refresh_git();

    app.run_action("git.rebase_interactive");
    type_str(&mut app, "HEAD~2");
    app.on_key(keycode(KeyCode::Enter));
    app.on_key(key('e'));
    app.on_key(keycode(KeyCode::Enter));
    assert!(vix::git::rebase_in_progress(&dir), "edit stops the rebase");
    // A second rebase can't start while one is stopped.
    app.run_action("git.rebase_interactive");
    assert!(app.prompt.is_none());
    app.run_action("git.rebase_continue");
    assert!(!vix::git::rebase_in_progress(&dir));
    assert_eq!(t633_subjects(&dir), ["two", "one", "init"]);

    app.run_action("git.rebase_interactive");
    type_str(&mut app, "HEAD~1");
    app.on_key(keycode(KeyCode::Enter));
    app.on_key(key('e'));
    app.on_key(keycode(KeyCode::Enter));
    assert!(vix::git::rebase_in_progress(&dir));
    app.run_action("git.rebase_abort");
    assert!(!vix::git::rebase_in_progress(&dir));

    // Cherry-pick `one` onto a side branch made before it.
    let main = vix::git::branch(&dir).unwrap();
    fixture_git(&dir, &["switch", "-q", "-c", "side", "HEAD~2"]);
    app.refresh_git();
    app.run_action("git.cherry_pick");
    type_str(&mut app, &main);
    app.on_key(keycode(KeyCode::Enter));
    let log = app.git_log.as_ref().expect("the commit list opens");
    let offered: Vec<&str> = log.entries.iter().map(|e| e.subject.as_str()).collect();
    assert_eq!(offered, ["two", "one"], "only what `side` lacks");
    app.on_key(keycode(KeyCode::Down));
    app.on_key(key('c'));
    assert!(app.git_log.is_none());
    assert_eq!(t633_subjects(&dir), ["one", "init"]);
    assert!(dir.join("one.txt").is_file());

    // Nothing left to offer from `side` itself.
    app.run_action("git.cherry_pick");
    type_str(&mut app, "side");
    app.on_key(keycode(KeyCode::Enter));
    assert!(app.git_log.is_none());
    // In a plain Browse Log, `c` does nothing.
    app.run_action("git.browse_log");
    app.on_key(key('c'));
    assert!(app.git_log.is_some());
    assert_eq!(t633_subjects(&dir), ["one", "init"]);
    fs::remove_dir_all(dir.parent().unwrap()).ok();
}

/// `git diff` of `dir` with the prefixes Review expects.
pub(crate) fn t665_diff(dir: &Path) -> String {
    fixture_git(dir, &["diff", "--src-prefix=a/", "--dst-prefix=b/"])
}

/// `git diff --cached` of `dir`.
pub(crate) fn t665_cached(dir: &Path) -> String {
    fixture_git(dir, &["diff", "--cached"])
}

/// T665 follow-up: with the cursor in a hunk of the review, Stage Review Hunk
/// puts exactly that hunk in the index, and Discard Review Hunk asks first and
/// then undoes it in the working tree. Outside a hunk both only say so.
#[test]
fn review_stages_and_discards_the_hunk_under_the_cursor() {
    let dir = t634_repo("t665hunk");
    let file = dir.join("a.txt");
    let mut app = app_at(&dir);
    app.refresh_git();
    fs::write(&file, "one\ntwo\n").unwrap();
    app.open_review_from_diff("work", &t665_diff(&dir));
    let hunk_row = app.review.as_ref().unwrap().rendered.hunk_rows()[0];

    // On the title row: refused, nothing is asked or staged.
    app.editor.goto(1, None, app.layout.editor);
    app.run_action("git.review_stage_hunk");
    app.run_action("git.review_discard_hunk");
    assert!(app.confirm.is_none());
    assert!(!t665_cached(&dir).contains("+two"));

    // Stage the hunk.
    app.editor.goto(hunk_row + 2, None, app.layout.editor);
    app.run_action("git.review_stage_hunk");
    assert!(t665_cached(&dir).contains("+two"));

    // Discard asks; `n` keeps the change, `y` undoes it.
    app.run_action("git.review_discard_hunk");
    assert_eq!(
        app.confirm.as_ref().map(|c| c.kind),
        Some(vix::app::ConfirmKind::GitReviewDiscard)
    );
    app.on_key(key('n'));
    assert!(app.confirm.is_none());
    assert_eq!(fs::read_to_string(&file).unwrap(), "one\ntwo\n");
    app.run_action("git.review_discard_hunk");
    app.on_key(key('y'));
    assert!(app.confirm.is_none());
    assert_eq!(fs::read_to_string(&file).unwrap(), "one\n");

    // The hunk no longer applies: git's reason is reported, nothing changes.
    app.run_action("git.review_discard_hunk");
    app.on_key(key('y'));
    assert_eq!(fs::read_to_string(&file).unwrap(), "one\n");
    fs::remove_dir_all(dir.parent().unwrap()).ok();
}

/// T665 follow-up: `r` in the stash chooser reviews the highlighted stash.
#[test]
fn stash_chooser_r_opens_the_stash_in_review() {
    let dir = t634_repo("t665stash");
    let mut app = app_at(&dir);
    app.refresh_git();
    fs::write(dir.join("a.txt"), "one\ntwo\n").unwrap();
    app.run_action("git.stash");
    app.run_action("git.stash_list");
    app.on_key(key('r'));
    assert!(app.chooser.stash().is_none());
    let state = app.review.as_ref().expect("the stash opens in review");
    assert_eq!(state.review.range, "stash@{0}");
    assert_eq!(state.review.files[0].path, "a.txt");
    assert!(app.editor.active_tab().unwrap().text().contains("+two"));
    fs::remove_dir_all(dir.parent().unwrap()).ok();
}

/// T665 leftovers: Stage All Review Hunks stages a whole stash, and the
/// review is re-diffed afterwards (the stash itself is unchanged, so the
/// buffer still shows it with its comments).
#[test]
fn review_stage_all_stages_a_whole_stash() {
    let dir = t634_repo("t665all");
    let mut app = app_at(&dir);
    app.refresh_git();
    fs::write(dir.join("a.txt"), "one\ntwo\n").unwrap();
    fs::write(dir.join("b.txt"), "bee\n").unwrap();
    fixture_git(&dir, &["add", "b.txt"]);
    app.run_action("git.stash");
    assert!(!t665_cached(&dir).contains("+two"));
    app.run_action("git.stash_list");
    app.on_key(key('r'));
    assert!(app.review.is_some());
    app.run_action("git.review_stage_all");
    let cached = t665_cached(&dir);
    assert!(cached.contains("+two"), "{cached}");
    assert!(
        app.review.is_some(),
        "the review stays open after re-diffing"
    );
    fs::remove_dir_all(dir.parent().unwrap()).ok();
}

/// T665 leftovers: a hunk that touches a line with no trailing newline keeps
/// git's marker, so staging it applies.
#[test]
fn review_stages_a_hunk_with_a_no_newline_marker() {
    let dir = t634_repo("t665nonl");
    let mut app = app_at(&dir);
    app.refresh_git();
    fs::write(dir.join("a.txt"), "one").unwrap();
    app.open_review_from_diff("work", &t665_diff(&dir));
    assert!(
        app.editor
            .active_tab()
            .unwrap()
            .text()
            .contains("No newline")
    );
    let hunk_row = app.review.as_ref().unwrap().rendered.hunk_rows()[0];
    app.editor.goto(hunk_row + 2, None, app.layout.editor);
    app.run_action("git.review_stage_hunk");
    assert!(t665_cached(&dir).contains("No newline"));
    fs::remove_dir_all(dir.parent().unwrap()).ok();
}

/// T665: Discard All Review Hunks names the hunk and file counts in its
/// confirmation, does nothing on `n`, and on `y` undoes every hunk of every
/// file in the working tree.
#[test]
fn review_discard_all_confirms_with_counts_then_reverts_every_hunk() {
    let dir = t634_repo("t665discardall");
    fs::write(dir.join("b.txt"), "x\n").unwrap();
    fixture_git(&dir, &["add", "b.txt"]);
    fixture_git(&dir, &["commit", "-q", "-m", "b"]);
    let mut app = app_at(&dir);
    app.refresh_git();
    fs::write(dir.join("a.txt"), "ONE\n").unwrap();
    fs::write(dir.join("b.txt"), "x\ny\n").unwrap();
    app.open_review_from_diff("work", &t665_diff(&dir));
    let (hunks, files) = app.review.as_ref().unwrap().review.patch_counts();
    assert_eq!((hunks, files), (2, 2));

    app.run_action("git.review_discard_all");
    let confirm = app.confirm.as_ref().expect("asks first");
    assert_eq!(confirm.kind, vix::app::ConfirmKind::GitReviewDiscardAll);
    assert!(
        confirm.message.contains('2'),
        "the counts are named: {}",
        confirm.message
    );
    app.on_key(key('n'));
    assert!(app.confirm.is_none());
    assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "ONE\n");

    app.run_action("git.review_discard_all");
    app.on_key(key('y'));
    assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "one\n");
    assert_eq!(fs::read_to_string(dir.join("b.txt")).unwrap(), "x\n");
    assert!(t665_diff(&dir).is_empty(), "nothing left to discard");
    fs::remove_dir_all(dir.parent().unwrap()).ok();
}

/// T665: when a hunk no longer fits, nothing is discarded (git applies the
/// patch all or nothing) and git's reason is reported, not swallowed.
#[test]
fn review_discard_all_refuses_atomically_when_a_hunk_no_longer_fits() {
    let dir = t634_repo("t665allfail");
    let mut app = app_at(&dir);
    app.refresh_git();
    fs::write(dir.join("a.txt"), "ONE\n").unwrap();
    app.open_review_from_diff("work", &t665_diff(&dir));
    // The file moves on after the review was opened.
    fs::write(dir.join("a.txt"), "something else\n").unwrap();
    let before = app.messages.items.len();
    app.run_action("git.review_discard_all");
    app.on_key(key('y'));
    assert_eq!(
        fs::read_to_string(dir.join("a.txt")).unwrap(),
        "something else\n",
        "no partial discard"
    );
    assert_eq!(
        app.messages.items.len(),
        before + 1,
        "git's reason is reported"
    );
    // Outside a review the action only says so.
    let mut plain = app_at(&dir);
    plain.run_action("git.review_discard_all");
    assert!(plain.confirm.is_none());
    fs::remove_dir_all(dir.parent().unwrap()).ok();
}

/// The text of a drawn frame, one string per terminal row.
fn t665_frame_rows(app: &mut App, width: u16) -> Vec<String> {
    use ratatui::{Terminal, backend::TestBackend};
    let mut term = Terminal::new(TestBackend::new(width, 30)).unwrap();
    term.draw(|f| vix::ui::draw(app, f)).unwrap();
    let buf = term.backend().buffer().clone();
    (0..buf.area.height)
        .map(|y| {
            (0..buf.area.width)
                .map(|x| buf[(x, y)].symbol().to_string())
                .collect()
        })
        .collect()
}

/// T665: `v` (and the action) switch the review to the two-pane view: the
/// old line shows left of the new one on the same screen row. A terminal
/// that is too narrow falls back to the inline buffer, and the setting
/// chooses the view a review opens in.
#[test]
fn review_two_pane_view_aligns_old_left_new_right_and_falls_back_when_narrow() {
    let dir = unique_dir("review-panes");
    let mut app = app_at(&dir);
    app.open_review_from_diff("a..b", REVIEW_DIFF);
    let inline = t665_frame_rows(&mut app, 160);
    assert!(
        inline.iter().any(|r| r.contains("-old")),
        "inline shows -old"
    );

    app.on_key(key('v'));
    assert!(app.review.as_ref().unwrap().side_by_side);
    let rows = t665_frame_rows(&mut app, 160);
    let row = rows
        .iter()
        .find(|r| r.contains("old"))
        .expect("the old line is drawn");
    let old_at = row.find("old").unwrap();
    assert!(
        row.find("new").is_some_and(|n| n > old_at),
        "new text is right of old on the same row: {row:?}"
    );
    assert!(!rows.iter().any(|r| r.contains("-old")), "no inline marker");

    // Too narrow: inline again, though the view stays switched on.
    let narrow = t665_frame_rows(&mut app, 40);
    assert!(app.review.as_ref().unwrap().side_by_side);
    assert!(narrow.iter().any(|r| r.contains("-old")));

    // The action toggles back.
    app.run_action("git.review_toggle_view");
    assert!(!app.review.as_ref().unwrap().side_by_side);

    // Outside a review the toggle only says so.
    let mut plain = app_at(&dir);
    plain.run_action("git.review_toggle_view");
    assert!(plain.review.is_none());

    // The setting picks the opening view.
    let mut set = app_at(&dir);
    set.settings.review_view = "side_by_side".to_string();
    set.open_review_from_diff("a..b", REVIEW_DIFF);
    assert!(set.review.as_ref().unwrap().side_by_side);
    fs::remove_dir_all(&dir).ok();
}

#[test]
#[cfg(feature = "git")]
fn conflict_list_navigation_keys_move_the_selection() {
    let mut app = app_at(Path::new("."));
    buffer_with(&mut app, TWO_CONFLICTS, 0);
    app.run_action("git.conflict_list");
    app.on_key(keycode(KeyCode::End));
    assert_eq!(app.conflict_list.as_ref().unwrap().selected, 1);
    app.on_key(keycode(KeyCode::Up));
    assert_eq!(app.conflict_list.as_ref().unwrap().selected, 0);
    app.on_key(keycode(KeyCode::PageDown));
    assert_eq!(app.conflict_list.as_ref().unwrap().selected, 1);
    app.on_key(keycode(KeyCode::PageUp));
    assert_eq!(app.conflict_list.as_ref().unwrap().selected, 0);
    app.on_key(keycode(KeyCode::End));
    app.on_key(keycode(KeyCode::Home));
    assert_eq!(app.conflict_list.as_ref().unwrap().selected, 0);
    app.on_key(keycode(KeyCode::Esc));
    assert!(app.conflict_list.is_none());
}

#[test]
#[cfg(feature = "git")]
fn conflict_list_theirs_and_both_keys_resolve() {
    let mut app = app_at(Path::new("."));
    buffer_with(&mut app, TWO_CONFLICTS, 0);
    app.run_action("git.conflict_list");
    app.on_key(key('t'));
    app.on_key(key('b'));
    let content = app.editor.active_tab().unwrap().editor.get_content();
    assert!(content.contains("theirs1") && !content.contains("ours1"));
    assert!(content.contains("ours2") && content.contains("theirs2"));
}

#[test]
#[cfg(feature = "git")]
fn conflict_list_click_selects_a_row_and_jumps() {
    let mut app = app_at(Path::new("."));
    buffer_with(&mut app, TWO_CONFLICTS, 0);
    app.run_action("git.conflict_list");
    draw_frame(&mut app, 100, 30);
    let r = app.layout.conflict_list;
    // A click outside the list is ignored; a non-click event too.
    app.on_mouse(click(0, 0));
    app.on_mouse(mouse(MouseEventKind::Moved, r.x, r.y));
    assert!(app.conflict_list.is_some());
    app.on_mouse(click(r.x, r.y + 1));
    assert_eq!(app.editor.cursor_1based().0, 8, "second conflict's marker");
}

#[test]
#[cfg(feature = "git")]
fn diff_goto_walks_hunks_and_wraps() {
    let (dir, mut app) = app_with_a_committed_file("diff-goto");
    app.run_action("git.diff_next");
    assert!(app.status == t!("status.no_changes"), "{}", app.status);
    let tab = app.editor.active_tab_mut().unwrap();
    tab.editor.set_content("ONE\ntwo\nTHREE\n");
    app.refresh_git_gutter();
    app.run_action("git.diff_next");
    let first = app.editor.cursor_1based().0;
    app.run_action("git.diff_next");
    let second = app.editor.cursor_1based().0;
    assert_ne!(first, second);
    app.run_action("git.diff_next"); // wraps to the first hunk
    assert_eq!(app.editor.cursor_1based().0, first);
    app.run_action("git.diff_prev"); // wraps back to the last
    assert_eq!(app.editor.cursor_1based().0, second);
    app.run_action("git.diff_prev");
    assert_eq!(app.editor.cursor_1based().0, first);
    fs::remove_dir_all(&dir).ok();
}

/// T800i: a nested CODEOWNERS match. `.github/CODEOWNERS` wins over the root
/// one, the last matching rule wins (the subproject's `src/` over its
/// parent), a GitLab section adds its own owners, and the path is matched
/// from the repository's top level even with the workspace opened below it.
#[test]
fn code_owners_name_the_nested_owner_of_the_active_file() {
    use crate::app::info_panel::InfoSlot as _;
    let dir = dunce::canonicalize(unique_dir("code-owners")).unwrap();
    init_git_repo(&dir, "Test");
    let src = dir.join("services/p2/src");
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(dir.join(".github")).unwrap();
    fs::write(src.join("main.rs"), "fn main() {}\n").unwrap();
    fs::write(dir.join("CODEOWNERS"), "* @root-file-loses\n").unwrap();
    fs::write(
        dir.join(".github/CODEOWNERS"),
        "* @everyone\n/services/ @services\n/services/p2/src/ @p2-team @alice\n/services/p2/README.md @docs\n[Security]\n*.rs @security\n",
    )
    .unwrap();
    commit_all(&dir, "seed");

    for root in [dir.clone(), dir.join("services")] {
        let mut app = app_at(&root);
        app.refresh_git();
        app.open_initial(&src.join("main.rs"));
        app.run_action("git.code_owners");
        assert!(
            app.status.contains("services/p2/src/main.rs")
                && app.status.contains("@p2-team @alice; [Security] @security")
                && app.status.contains(".github/CODEOWNERS"),
            "status: {}",
            app.status
        );
        assert!(!app.status.contains("@services") && !app.status.contains("@root-file-loses"));

        app.run_action("tools.file_info");
        let label = t!("info.code_owners").to_string();
        let row = app
            .info
            .file_info()
            .and_then(|p| p.rows.iter().find(|r| r.label == label))
            .map(|r| r.value.clone());
        assert_eq!(
            row.as_deref(),
            Some("@p2-team @alice; [Security] @security")
        );
    }

    // Without any CODEOWNERS file the panel has no such row and the
    // action says so.
    fs::remove_file(dir.join(".github/CODEOWNERS")).unwrap();
    fs::remove_file(dir.join("CODEOWNERS")).unwrap();
    let mut app = app_at(&dir);
    app.open_initial(&src.join("main.rs"));
    app.run_action("git.code_owners");
    assert_eq!(app.status, t!("status.code_owners_no_file"));
    fs::remove_dir_all(&dir).ok();
}

/// Commenting on a review line updates the count the status line shows
/// (it kept saying "0 comments"), and the review tab, which is no file,
/// gets no change gutter: in a repository every one of its lines was
/// marked as added.
#[cfg(feature = "git")]
#[test]
fn a_review_comment_updates_the_status_and_the_review_tab_has_no_gutter() {
    const DIFF: &str = "\
diff --git a/a.txt b/a.txt
--- a/a.txt
+++ b/a.txt
@@ -1,2 +1,2 @@
 keep
-old
+new
";
    let dir = unique_dir("ux4-review-status");
    fs::create_dir_all(&dir).unwrap();
    let dir = dunce::canonicalize(&dir).unwrap();
    init_git_repo(&dir, "Test");
    fs::write(dir.join("a.txt"), "keep\nold\n").unwrap();
    commit_all(&dir, "init");
    let mut app = app_at(&dir);
    app.refresh_git();
    app.open_review_from_diff("main..feat", DIFF);
    app.refresh_git_gutter();
    assert!(
        app.editor
            .active_tab()
            .unwrap()
            .editor
            .gutter_marks()
            .is_none_or(Vec::is_empty),
        "no change marks on the review tab"
    );
    let row = app
        .editor
        .active_tab()
        .unwrap()
        .text()
        .lines()
        .position(|l| l == "+new")
        .unwrap();
    app.editor.goto(row + 1, None, app.layout.editor);
    app.run_action("git.review_comment");
    for c in "why?".chars() {
        app.on_key(key(c));
    }
    app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(
        app.status,
        t!(
            "status.git_review_opened",
            range = "main..feat",
            files = 1,
            comments = 1
        )
        .to_string()
    );
}

// ----- merge editor (T937) ------------------------------------------------

/// The base of the merge editor fixture: seven lines.
#[cfg(feature = "git")]
const MERGE_BASE: &str = "one\ntwo\nthree\nfour\nfive\nsix\nseven\n";

/// A repo where `git merge topic` stopped on a conflict in `f.txt`: line 1
/// changed only on `main` (yours), line 4 on both sides (the conflict),
/// line 7 only on `topic` (theirs). The app has `f.txt` open.
#[cfg(feature = "git")]
fn conflicted_merge(tag: &str) -> (PathBuf, App) {
    let dir = unique_dir(tag);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let dir = dunce::canonicalize(&dir).unwrap();
    init_git_repo(&dir, "Test");
    fs::write(dir.join("f.txt"), MERGE_BASE).unwrap();
    commit_all(&dir, "base");
    fixture_git(&dir, &["checkout", "-q", "-b", "topic"]);
    fs::write(
        dir.join("f.txt"),
        "one\ntwo\nthree\nfour-theirs\nfive\nsix\nSEVEN\n",
    )
    .unwrap();
    commit_all(&dir, "theirs");
    fixture_git(&dir, &["checkout", "-q", "main"]);
    fs::write(
        dir.join("f.txt"),
        "ONE\ntwo\nthree\nfour-yours\nfive\nsix\nseven\n",
    )
    .unwrap();
    commit_all(&dir, "yours");
    fixture_conflicting_merge(&dir, "topic");
    let mut app = app_at(&dir);
    app.refresh_git();
    app.open_initial(&dir.join("f.txt"));
    (dir, app)
}

/// The files git still lists as unmerged in `dir`.
#[cfg(feature = "git")]
fn unmerged(dir: &Path) -> String {
    fixture_git(dir, &["diff", "--name-only", "--diff-filter=U"])
}

#[test]
#[cfg(feature = "git")]
fn merge_editor_resolves_a_real_conflicted_merge_and_stages_it() {
    let (dir, mut app) = conflicted_merge("merge-editor");
    app.run_action("git.merge_editor");
    let m = app.git_merge.as_ref().expect("the merge editor opened");
    assert!(m.has_base, "the base came from the index's stage 1");
    assert_eq!(
        (m.change_count(), m.conflicts_left(), m.pending()),
        (3, 1, 2)
    );
    assert_eq!(app.open_overlay_names(), ["GitMerge"]);
    let screen = draw_frame(&mut app, 160, 30);
    for text in ["four-theirs", "four-yours", "<<<<<<< yours"] {
        assert!(screen.contains(text), "{text} is drawn:\n{screen}");
    }
    assert!(screen.contains(&t!("ui.git_merge_result").to_string()));

    // Saving with decisions left writes the markers back and stages nothing.
    app.on_key(key('s'));
    assert!(app.git_merge.is_some(), "still open with decisions left");
    assert_eq!(
        app.status,
        t!("status.git_merge_saved", path = "f.txt", count = 3).to_string()
    );
    assert!(
        fs::read_to_string(dir.join("f.txt"))
            .unwrap()
            .contains("<<<<<<< yours")
    );
    assert_eq!(unmerged(&dir).trim(), "f.txt");

    // Apply the two one-sided changes, show the base, take theirs, save.
    app.on_key(key('a'));
    assert_eq!(
        app.status,
        t!("status.git_merge_applied", count = 2).to_string()
    );
    app.on_key(key('v'));
    assert!(app.git_merge.as_ref().unwrap().show_base);
    assert!(draw_frame(&mut app, 160, 30).contains(&t!("ui.git_merge_base").to_string()));
    app.on_key(keycode(KeyCode::Left));
    app.on_key(key('s'));
    assert!(app.git_merge.is_none(), "closed once resolved");
    assert_eq!(
        app.status,
        t!("status.git_merge_resolved", path = "f.txt").to_string()
    );
    assert_eq!(
        fs::read_to_string(dir.join("f.txt")).unwrap(),
        "ONE\ntwo\nthree\nfour-theirs\nfive\nsix\nSEVEN\n"
    );
    assert_eq!(unmerged(&dir).trim(), "", "git add marked it resolved");
    let tab = app.editor.active_tab().unwrap();
    assert!(!tab.dirty, "the open buffer holds the saved result");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[cfg(feature = "git")]
fn merge_editor_keys_move_decide_undo_and_close() {
    let (dir, mut app) = conflicted_merge("merge-editor-keys");
    app.run_action("git.merge_editor");
    let selected = |app: &App| app.git_merge.as_ref().unwrap().selected;
    assert_eq!(selected(&app), Some(2), "the conflict is highlighted first");
    app.on_key(key('n'));
    assert_eq!(selected(&app), Some(4));
    app.on_key(key('p'));
    app.on_key(keycode(KeyCode::Up));
    assert_eq!(selected(&app), Some(0));
    app.on_key(func(7));
    app.on_key(keycode(KeyCode::Down));
    assert_eq!(selected(&app), Some(4));
    app.on_key(key('p'));
    for (k, expect) in [
        (key('b'), "one\ntwo\nthree\nfour-yours\nfour-theirs\n"),
        (key('i'), "one\ntwo\nthree\nfour\n"),
        (keycode(KeyCode::Right), "one\ntwo\nthree\nfour-yours\n"),
    ] {
        app.on_key(k);
        assert!(
            app.git_merge.as_ref().unwrap().result().starts_with(expect),
            "{expect}"
        );
        app.on_key(key('u'));
        assert_eq!(app.git_merge.as_ref().unwrap().conflicts_left(), 1);
    }
    app.on_key(esc());
    assert!(app.git_merge.is_none());
    assert_eq!(app.status, t!("status.git_merge_closed").to_string());
    assert_eq!(unmerged(&dir).trim(), "f.txt", "closing changes nothing");

    // An edited buffer is not replaced under the user.
    app.on_key(key('x'));
    app.run_action("git.merge_editor");
    assert!(app.git_merge.is_none());
    assert_eq!(
        app.status,
        t!("status.git_merge_dirty", path = "f.txt").to_string()
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[cfg(feature = "git")]
fn merge_editor_reads_markers_when_git_has_no_stages() {
    let dir = unique_dir("merge-editor-markers");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let dir = dunce::canonicalize(&dir).unwrap();
    init_git_repo(&dir, "Test");
    fs::write(dir.join("plain.txt"), "nothing\n").unwrap();
    fs::write(dir.join("m.txt"), TWO_CONFLICTS).unwrap();
    commit_all(&dir, "seed");
    let mut app = app_at(&dir);
    app.refresh_git();
    app.open_initial(&dir.join("plain.txt"));
    app.run_action("git.merge_editor");
    assert!(app.git_merge.is_none());
    assert_eq!(app.status, t!("status.no_conflict").to_string());

    app.open_initial(&dir.join("m.txt"));
    app.run_action("git.merge_editor");
    let m = app.git_merge.as_ref().expect("opened from the markers");
    assert!(!m.has_base);
    assert_eq!(m.conflicts_left(), 2);
    app.on_key(key('v'));
    assert_eq!(app.status, t!("status.git_merge_no_base").to_string());
    app.on_key(key('o'));
    app.on_key(key('n'));
    app.on_key(key('t'));
    app.on_key(ctrl('s'));
    assert!(app.git_merge.is_none());
    let saved = fs::read_to_string(dir.join("m.txt")).unwrap();
    assert!(
        saved.contains("ours1") && saved.contains("theirs2"),
        "{saved}"
    );
    assert!(
        !saved.contains("theirs1") && !saved.contains("<<<<<<<"),
        "{saved}"
    );
    let _ = fs::remove_dir_all(&dir);
}

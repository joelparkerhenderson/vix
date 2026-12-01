//! A workspace root given through a symlink (macOS's `/tmp` is
//! `/private/tmp`, or a symlinked project directory). Open tabs and
//! language servers hold canonical paths, so every surface that names a
//! file relative to the root must match it by either spelling
//! ([`App::path_under_root`], [`App::root_relative`]); before, these
//! showed (or acted on) the whole absolute path.
#![cfg(unix)]

use std::path::{Path, PathBuf};

use ratatui::layout::Rect;

use super::App;
use crate::settings::Settings;
use crate::test_scratch::Scratch;

/// A real workspace, a symlink to it, and an app rooted at the symlink with
/// `files` written into the workspace.
struct Linked {
    app: App,
    real: Scratch,
    link: PathBuf,
    _holder: Scratch,
}

fn linked(tag: &str, files: &[(&str, &str)]) -> Linked {
    let real = Scratch::new(tag);
    for (name, body) in files {
        let p = real.path().join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, body).unwrap();
    }
    let holder = Scratch::new(&format!("{tag}-link"));
    let link = holder.path().join("ws");
    std::os::unix::fs::symlink(real.path(), &link).unwrap();
    let mut settings = Settings::default();
    settings.editor_behavior.local_history_keep = 0;
    let mut app = App::new(link.clone(), settings).with_session_path(holder.path().join("s.toml"));
    app.layout.editor = Rect::new(0, 0, 80, 24);
    Linked {
        app,
        real,
        link,
        _holder: holder,
    }
}

impl Linked {
    /// Open `rel` through the symlinked root; the tab holds its real path.
    fn open(&mut self, rel: &str) {
        self.app.open_path(&self.link.join(rel), false);
        let held = self.app.active_path().expect("a file tab");
        assert_eq!(
            held,
            self.real.path().join(rel),
            "tabs hold canonical paths"
        );
    }

    fn real_text(&self) -> String {
        self.real.path().to_string_lossy().into_owned()
    }
}

#[test]
fn the_helpers_match_a_canonical_path_under_a_symlinked_root() {
    let w = linked("rr-helpers", &[("src/a.rs", "")]);
    let canonical = w.real.path().join("src/a.rs");
    assert_eq!(
        w.app.path_under_root(&canonical),
        Some(PathBuf::from("src/a.rs"))
    );
    assert_eq!(w.app.root_relative(&canonical), "src/a.rs");
    assert_eq!(w.app.root_relative(&w.link.join("src/a.rs")), "src/a.rs");
    assert_eq!(
        w.app.path_under_root(Path::new("/definitely/elsewhere")),
        None
    );
}

#[test]
fn org_store_link_and_agenda_lock_name_the_file_relative_to_the_root() {
    let mut w = linked("rr-org", &[("notes/todo.org", "* TODO a\n")]);
    w.open("notes/todo.org");
    w.app.run_action("org.link.store");
    assert_eq!(
        w.app.stored_org_link.as_deref(),
        Some("[[file:notes/todo.org::1][notes/todo.org:1]]")
    );
    w.app.run_action("org.agenda.lock");
    assert_eq!(
        w.app.status,
        t!("status.org_agenda_locked", path = "notes/todo.org").to_string()
    );
    assert!(!w.app.status.contains(&w.real_text()), "{}", w.app.status);
}

#[test]
fn edit_directory_names_the_active_files_directory_relative_to_the_root() {
    let mut w = linked("rr-diredit", &[("sub/a.txt", "a\n")]);
    w.open("sub/a.txt");
    w.app.run_action("explorer.edit_directory");
    assert_eq!(
        w.app.status,
        t!("status.dir_edit_opened", path = "sub", count = 1).to_string()
    );
}

#[test]
fn a_picker_preview_titles_a_canonical_path_relative_to_the_root() {
    let w = linked("rr-preview", &[("src/lib.rs", "fn f() {}\n")]);
    let mut app = w.app;
    let (title, _) = app
        .picker_preview(
            super::command_palette::PreviewSource::File(w.real.path().join("src/lib.rs")),
            1,
        )
        .expect("a preview");
    assert_eq!(title, "src/lib.rs");
}

#[cfg(feature = "git")]
#[test]
fn git_actions_on_the_active_file_work_under_a_symlinked_root() {
    let mut w = linked("rr-git", &[("a.txt", "one\ntwo\n")]);
    let repo = w.real.to_path_buf();
    let run = |args: &[&str]| crate::git::run(&repo, args).unwrap();
    run(&["init", "-q", "-b", "main"]);
    run(&["config", "user.name", "Test"]);
    run(&["config", "user.email", "test@example.invalid"]);
    run(&["config", "commit.gpgsign", "false"]);
    run(&["config", "core.hooksPath", "/dev/null"]);
    run(&["add", "-A"]);
    run(&["commit", "-q", "-m", "seed"]);
    w.app.refresh_git();
    w.open("a.txt");
    // The hunk comes from HEAD's blob, found by the relative path; staging it
    // used to fail as "outside workspace".
    let tab = w.app.editor.active_tab_mut().unwrap();
    tab.editor.set_content("one\nTWO\n");
    tab.editor.set_cursor_line(1);
    w.app.run_action("git.stage_hunk");
    assert_eq!(
        run(&["diff", "--cached", "--name-only"]).trim(),
        "a.txt",
        "{}",
        w.app.status
    );
    w.app.run_action("git.file_history");
    assert_ne!(w.app.status, t!("status.git_no_file_history").to_string());
    w.app.run_action("git.diff_head");
    assert_ne!(w.app.status, t!("status.blame_no_file").to_string());
}

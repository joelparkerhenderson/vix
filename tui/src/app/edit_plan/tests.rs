//! T923: a plan built by each of the five sources, applied after its file
//! changed, is skipped and the newer text is kept.

use std::fs;

use vix_edit_plan::{FileOutcome, Outcome, Skip};
use vix_input::KeyCode;

use super::PlanMode;
use crate::app::App;
use crate::app::cov4::{alt, app_at, code, key, temp};

fn type_str(app: &mut App, s: &str) {
    for c in s.chars() {
        app.on_key(key(c));
    }
}

/// Every operation of `out` was skipped because its file changed.
fn all_changed(out: &Outcome) -> bool {
    !out.files.is_empty()
        && out
            .files
            .iter()
            .all(|(_, o)| *o == FileOutcome::Skipped(Skip::Changed))
}

#[test]
fn replace_in_files_plan_skips_a_changed_file() {
    let dir = temp("t923-text");
    let a = dir.join("a.txt");
    fs::write(&a, "beta\n").unwrap();
    let mut app = app_at(&dir);
    app.run_action("search.workspace_replace");
    type_str(&mut app, "beta");
    app.on_key(code(KeyCode::Tab));
    type_str(&mut app, "Z");
    app.on_key(code(KeyCode::Enter));
    let rc = app.replace_confirm.take().expect("preview");
    let review = app.replace_review.take().expect("review");
    let plan = review.edit_plan(&rc.plan);
    fs::write(&a, "beta\nnewer\n").unwrap();
    let (out, _) = app.apply_plan(&plan, PlanMode::Review);
    assert!(all_changed(&out), "{out:?}");
    assert_eq!(fs::read_to_string(&a).unwrap(), "beta\nnewer\n");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn structural_replace_plan_skips_a_changed_file() {
    let dir = temp("t923-structural");
    let a = dir.join("a.txt");
    fs::write(&a, "add(1, 2);\n").unwrap();
    let mut app = app_at(&dir);
    app.run_action("edit.structural_replace_workspace");
    type_str(&mut app, "add($X, $Y)");
    app.on_key(code(KeyCode::Enter));
    type_str(&mut app, "sum($X, $Y)");
    app.on_key(code(KeyCode::Enter));
    let rc = app.replace_confirm.take().expect("preview");
    let review = app.replace_review.take().expect("review");
    let plan = review.edit_plan(&rc.plan);
    fs::write(&a, "add(1, 2);\nadd(3, 4);\n").unwrap();
    let (out, _) = app.apply_plan(&plan, PlanMode::Review);
    assert!(all_changed(&out), "{out:?}");
    assert_eq!(fs::read_to_string(&a).unwrap(), "add(1, 2);\nadd(3, 4);\n");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn editable_results_plan_skips_a_changed_file() {
    let dir = temp("t923-results");
    let a = dir.join("a.txt");
    fs::write(&a, "needle line\n").unwrap();
    let mut app = app_at(&dir);
    app.run_action("search.workspace");
    type_str(&mut app, "needle");
    app.wait_for_workspace_search();
    app.on_key(alt('e'));
    let content = app.editor.active_tab().unwrap().text();
    let end = content.lines().next().unwrap().chars().count();
    app.editor.active_tab_mut().unwrap().editor.set_cursor(end);
    type_str(&mut app, " EDITED");
    assert!(app.plan_wgrep_confirm(None), "{}", app.status);
    let wc = app.wgrep_confirm.take().expect("confirm");
    let review = app.wgrep_review.take().expect("review");
    let plan = review.edit_plan(&wc.plan);
    // The same line, other text elsewhere: the plan's whole-file text is stale.
    fs::write(&a, "needle line\nadded\n").unwrap();
    let (out, _) = app.apply_plan(&plan, PlanMode::Review);
    assert!(all_changed(&out), "{out:?}");
    assert_eq!(fs::read_to_string(&a).unwrap(), "needle line\nadded\n");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn language_server_plan_skips_a_changed_file() {
    use crate::lsp_core::{Position, Range};
    let dir = temp("t923-lsp");
    let b = dir.join("b.rs");
    fs::write(&b, "let x = 1;\n").unwrap();
    let mut app = app_at(&dir);
    let range = Range {
        start: Position {
            line: 0,
            character: 4,
        },
        end: Position {
            line: 0,
            character: 5,
        },
    };
    let plan = app.lsp_edit_plan(&[(b.clone(), vec![(range, "y".to_string())])]);
    assert_eq!(plan.len(), 1);
    fs::write(&b, "let x = 2;\n").unwrap();
    let (out, changed) = app.apply_plan(&plan, PlanMode::Lsp);
    assert!(all_changed(&out), "{out:?}");
    assert!(changed.is_empty(), "nothing to revert");
    assert_eq!(fs::read_to_string(&b).unwrap(), "let x = 2;\n");
    fs::remove_dir_all(&dir).ok();
}

#[cfg(feature = "ai")]
#[test]
fn agent_plan_skips_a_changed_buffer() {
    let dir = temp("t923-agent");
    let a = dir.join("a.txt");
    fs::write(&a, "old\n").unwrap();
    let mut app = app_at(&dir);
    assert_eq!(app.acp_write(&a.to_string_lossy(), "agent\n"), None);
    let plan = app.ai_diff_plan.clone().expect("the write is a plan");
    let idx = app.editor.active;
    app.editor.tabs[idx].editor.set_content("user\n");
    let (out, _) = app.apply_plan(&plan, PlanMode::Agent);
    assert!(all_changed(&out), "{out:?}");
    assert_eq!(app.editor.tabs[idx].text(), "user\n");
    // Accepting the review goes through the same plan and is refused.
    app.ai_diff_apply();
    assert_eq!(app.editor.tabs[idx].text(), "user\n");
    assert_eq!(
        app.status,
        t!("msg.replace_target_changed", path = a.display()).to_string()
    );
    assert_eq!(fs::read_to_string(&a).unwrap(), "old\n", "nothing on disk");
    fs::remove_dir_all(&dir).ok();
}

/// A one-range edit of the first line: columns `from..to` become `new`.
fn first_line(from: u32, to: u32, new: &str) -> Vec<(vix_lsp_core::Range, String)> {
    let at = |character| vix_lsp_core::Position { line: 0, character };
    let range = vix_lsp_core::Range {
        start: at(from),
        end: at(to),
    };
    vec![(range, new.to_string())]
}

/// T959: a closed file is edited as the editor decodes it, so a byte-order
/// mark is not column 0 and survives; the bytes match an edit of the same
/// file open in a tab and saved.
#[test]
fn a_closed_file_with_a_byte_order_mark_is_edited_like_an_open_one() {
    let utf16 = |s: &str| -> Vec<u8> {
        let mut out = vec![0xFF, 0xFE];
        out.extend(s.encode_utf16().flat_map(u16::to_le_bytes));
        out
    };
    let cases: [(&str, Vec<u8>, Vec<u8>); 2] = [
        (
            "utf8",
            b"\xEF\xBB\xBFabc\n".to_vec(),
            b"\xEF\xBB\xBFXbc\n".to_vec(),
        ),
        ("utf16", utf16("abc\n"), utf16("Xbc\n")),
    ];
    for (name, before, after) in cases {
        let dir = temp(&format!("t959-{name}"));
        let closed = dir.join("closed.txt");
        let open = dir.join("open.txt");
        fs::write(&closed, &before).unwrap();
        fs::write(&open, &before).unwrap();
        let mut app = app_at(&dir);
        app.open_path(&open, false);
        app.apply_workspace_edit(&[
            (closed.clone(), first_line(0, 1, "X")),
            (open.clone(), first_line(0, 1, "X")),
        ]);
        app.run_action("file.save");
        assert_eq!(fs::read(&closed).unwrap(), after, "{name} closed");
        assert_eq!(fs::read(&open).unwrap(), after, "{name} open");
        app.revert_workspace_edit();
        assert_eq!(fs::read(&closed).unwrap(), before, "{name} reverted");
        fs::remove_dir_all(&dir).ok();
    }
}

/// T961: after apply and save, a revert leaves the buffer differing from the
/// file, so it is unsaved and Save All writes it.
#[test]
fn a_revert_after_a_save_is_unsaved_until_it_is_written() {
    let dir = temp("t961");
    let a = dir.join("a.txt");
    fs::write(&a, "a\n").unwrap();
    let mut app = app_at(&dir);
    app.open_path(&a, false);
    app.apply_workspace_edit(&[(a.clone(), first_line(0, 1, "b"))]);
    app.revert_workspace_edit();
    assert!(
        !app.editor.active_tab().unwrap().dirty,
        "back to the saved text"
    );

    app.apply_workspace_edit(&[(a.clone(), first_line(0, 1, "b"))]);
    app.run_action("file.save");
    app.revert_workspace_edit();
    assert_eq!(app.editor.active_tab().unwrap().text(), "a\n");
    assert!(app.editor.active_tab().unwrap().dirty);
    app.run_action("file.save_all");
    assert_eq!(fs::read_to_string(&a).unwrap(), "a\n");
    fs::remove_dir_all(&dir).ok();
}

/// T962: a previewed edit reads each file once, so the diff, the
/// fingerprint and the later check are all of the same text; a file that
/// cannot be read is shown and left out of what applies.
#[test]
fn a_preview_reads_each_file_once_and_never_applies_an_unreadable_one() {
    use std::cell::Cell;
    use std::path::{Path, PathBuf};

    use crate::lsp_core::Encoding;

    let edits = vec![
        (PathBuf::from("a.txt"), first_line(0, 1, "X")),
        (PathBuf::from("gone.txt"), first_line(0, 1, "X")),
    ];
    let reads = Cell::new(0);
    // Every read of `a.txt` returns the next revision.
    let read = |path: &Path| {
        if path != Path::new("a.txt") {
            return Err("permission denied".to_string());
        }
        reads.set(reads.get() + 1);
        Ok(format!("{} revision\n", reads.get()))
    };
    let reviewed = crate::app::workspace_edit::review_edits(&edits, |_| Encoding::Utf16, read);
    assert_eq!(reads.get(), 1);
    assert!(reviewed.body.contains("-1 revision") && reviewed.body.contains("+X revision"));
    assert!(
        reviewed.body.contains("permission denied"),
        "{}",
        reviewed.body
    );
    assert_eq!(
        reviewed.plan.paths().collect::<Vec<_>>(),
        [Path::new("a.txt")]
    );
    assert_eq!(
        reviewed.plan.ops()[0].source(),
        Some(vix_edit_plan::Fingerprint::of("1 revision\n"))
    );
    assert_eq!(
        reviewed.unreadable,
        [(PathBuf::from("gone.txt"), "permission denied".to_string())]
    );
}

/// T963: a language server does not change a tab locked with View → Read
/// Only, nor a closed file under `read_only_paths`; the outcome is partial,
/// and a revert leaves a file locked since the edit alone.
#[test]
fn a_language_server_edit_leaves_locked_files_alone() {
    let dir = temp("t963");
    let locked = dir.join("locked.txt");
    let open = dir.join("open.txt");
    let vendor = dir.join("vendor");
    fs::create_dir_all(&vendor).unwrap();
    let dep = vendor.join("dep.txt");
    for f in [&locked, &open, &dep] {
        fs::write(f, "a\n").unwrap();
    }
    let mut app = app_at(&dir);
    app.editor.read_only_paths = vix_fileops::PathPatterns::new(&["**/vendor/**"]);
    app.open_path(&locked, false);
    app.run_action("view.read_only");
    assert!(app.editor.active_tab().unwrap().read_only);
    app.open_path(&open, false);

    let out = app.apply_workspace_edit(&[
        (locked.clone(), first_line(0, 1, "b")),
        (open.clone(), first_line(0, 1, "b")),
        (dep.clone(), first_line(0, 1, "b")),
    ]);
    let tab_text = |app: &App, name: &std::path::Path| {
        let tab = app
            .editor
            .tabs
            .iter()
            .find(|t| t.path.as_deref() == Some(name));
        tab.expect("tab").text()
    };
    assert_eq!(tab_text(&app, &locked), "a\n");
    assert_eq!(tab_text(&app, &open), "b\n");
    assert_eq!(fs::read_to_string(&dep).unwrap(), "a\n");
    assert_eq!(out.skipped_paths(), [locked.as_path(), dep.as_path()]);

    app.run_action("view.read_only");
    app.revert_workspace_edit();
    assert_eq!(tab_text(&app, &open), "b\n", "locked since the edit");
    assert!(app.status.contains("open.txt"), "{}", app.status);
    fs::remove_dir_all(&dir).ok();
}

/// T988: opening a file after a closed-file LSP edit must not block
/// `lsp.revert_workspace_edit` while the buffer and disk stay unchanged,
/// whereas later buffer or disk edits must be left untouched.
#[test]
fn t988_revert_restores_file_opened_after_closed_lsp_edit() {
    // Case 1: open cleanly and revert.
    let dir = temp("t988-revert-open");
    let closed = dir.join("closed.txt");
    fs::write(&closed, "abc\n").unwrap();
    let mut app = app_at(&dir);
    let out = app.apply_workspace_edit(&[(closed.clone(), first_line(0, 1, "X"))]);
    assert_eq!(out.changed_paths().len(), 1);
    assert_eq!(fs::read_to_string(&closed).unwrap(), "Xbc\n");

    app.open_path(&closed, false);
    assert_eq!(app.editor.active_tab().unwrap().text(), "Xbc\n");
    app.revert_workspace_edit();
    assert_eq!(fs::read_to_string(&closed).unwrap(), "abc\n");
    assert_eq!(app.editor.active_tab().unwrap().text(), "abc\n");
    assert!(!app.editor.active_tab().unwrap().dirty);
    type_str(&mut app, "!");
    app.run_action("file.save");
    assert!(!app.editor.active_tab().unwrap().dirty);
    assert_eq!(fs::read_to_string(&closed).unwrap(), "!abc\n");

    // Case 2: buffer edited after opening -> leave both untouched.
    let dir2 = temp("t988-revert-buf-dirty");
    let closed2 = dir2.join("closed2.txt");
    fs::write(&closed2, "abc\n").unwrap();
    let mut app2 = app_at(&dir2);
    app2.apply_workspace_edit(&[(closed2.clone(), first_line(0, 1, "X"))]);
    app2.open_path(&closed2, false);
    app2.editor
        .active_tab_mut()
        .unwrap()
        .editor
        .set_content("Xbcy\n");
    app2.editor.active_tab_mut().unwrap().dirty = true;
    app2.revert_workspace_edit();
    assert_eq!(app2.editor.active_tab().unwrap().text(), "Xbcy\n");
    assert_eq!(fs::read_to_string(&closed2).unwrap(), "Xbc\n");

    // Case 3: disk edited after opening -> leave both untouched.
    let dir3 = temp("t988-revert-disk-changed");
    let closed3 = dir3.join("closed3.txt");
    fs::write(&closed3, "abc\n").unwrap();
    let mut app3 = app_at(&dir3);
    app3.apply_workspace_edit(&[(closed3.clone(), first_line(0, 1, "X"))]);
    app3.open_path(&closed3, false);
    fs::write(&closed3, "Zbc\n").unwrap();
    app3.revert_workspace_edit();
    assert_eq!(fs::read_to_string(&closed3).unwrap(), "Zbc\n");
    assert_eq!(app3.editor.active_tab().unwrap().text(), "Xbc\n");

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&dir2).ok();
    fs::remove_dir_all(&dir3).ok();
}

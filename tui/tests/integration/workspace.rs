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

#[test]
fn project_media_type_example_snippets_load() {
    // The bundled example files live under config/media-types/<type>/snippets/.
    // Repository-relative (this test's package lives in `tui/`).
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap_or_else(|| Path::new("."));
    let proj = "config/snippets/snippets.json";

    // Rust source maps to text/rust (no x- prefix) and loads its examples.
    assert_eq!(
        vix::media_type::for_extension("rs").unwrap().media_type,
        "text/rust"
    );
    let rust = vix::snippets::load_scoped(Some("text/rust"), root, proj);
    assert!(
        rust.iter().any(|s| s.prefixes.iter().any(|p| p == "fn")),
        "rust examples loaded"
    );

    // A few other languages resolve to the clean text/* or application/* types.
    assert_eq!(
        vix::media_type::for_extension("py").unwrap().media_type,
        "text/python"
    );
    assert_eq!(
        vix::media_type::for_extension("ts").unwrap().media_type,
        "text/typescript"
    );
    assert_eq!(
        vix::media_type::for_extension("cs").unwrap().media_type,
        "text/csharp"
    );
    assert_eq!(
        vix::media_type::for_extension("sql").unwrap().media_type,
        "application/sql"
    );
    let sql = vix::snippets::load_scoped(Some("application/sql"), root, proj);
    assert!(
        sql.iter().any(|s| s.prefixes.iter().any(|p| p == "select")),
        "sql examples loaded"
    );

    // Newly added languages resolve and load their example libraries.
    for (ext, mt) in [
        ("go", "text/go"),
        ("kt", "text/kotlin"),
        ("hs", "text/haskell"),
        ("ex", "text/elixir"),
        ("sh", "text/sh"),
        ("ps1", "text/powershell"),
        ("puml", "text/plantuml"),
        ("gv", "text/graphviz"),
        ("dot", "text/graphviz"),
        ("mmd", "text/mermaid"),
        ("mermaid", "text/mermaid"),
    ] {
        assert_eq!(
            vix::media_type::for_extension(ext).unwrap().media_type,
            mt,
            "{ext} → {mt}"
        );
        let snips = vix::snippets::load_scoped(Some(mt), root, proj);
        assert!(!snips.is_empty(), "{mt} examples loaded");
    }

    // PlantUML loads both the building blocks and the example gallery.
    let pl = vix::snippets::load_scoped(Some("text/plantuml"), root, proj);
    assert!(
        pl.iter().any(|s| s.name == "Sequence Diagram"),
        "plantuml gallery loaded"
    );
    assert!(pl.len() >= 50, "building blocks + gallery merged");

    // The Base column marks text vs binary content.
    assert!(vix::media_type::for_extension("rs").unwrap().is_text());
    assert!(!vix::media_type::for_extension("png").unwrap().is_text());
}

#[test]
fn project_snippet_expands_from_prefix_on_tab() {
    let dir = unique_dir("snippets-proj");
    fs::create_dir_all(dir.join("config/snippets")).unwrap();
    fs::write(
        dir.join("config/snippets/snippets.json"),
        r#"{ "Greet": { "prefix": "hi", "body": "Hello, ${1:world}!$0" } }"#,
    )
    .unwrap();
    let mut app = app_at(&dir);

    // Type the prefix, then Tab expands it (project-scoped snippet).
    for c in "hi".chars() {
        app.on_key(key(c));
    }
    app.on_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
    assert_eq!(app.editor.active_tab().unwrap().text(), "Hello, world!");
    // The first tabstop ("world") is selected for the snippet session.
    let sel = app
        .editor
        .active_tab_mut()
        .unwrap()
        .editor
        .get_selection_text();
    assert_eq!(sel.as_deref(), Some("world"));
}

#[test]
fn specs_reference_crates_by_their_workspace_paths() {
    // Guard against architecture drift in the *current* direction. Vix is a
    // workspace of `crates/vix-*` members, so a spec names one by its workspace
    // path (`crates/vix-find-panel/spec/index.md`). The flat, pre-workspace
    // spelling (`find_panel/spec/index.md`) is drift: those paths resolve to
    // nothing, and they describe a layout that no longer exists.
    //
    // This replaced a test asserting the opposite — that no spec may mention
    // `vix-editor` — written while the crates were briefly folded into modules.
    // That decision was reversed; the test outlived it and started failing
    // correct documentation.
    fn walk(dir: &Path, hits: &mut Vec<String>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if path.file_name().is_some_and(|n| n == "target") {
                    continue;
                }
                walk(&path, hits);
            } else if path.extension().is_some_and(|e| e == "md" || e == "tsv") {
                let text = fs::read_to_string(&path).unwrap_or_default();
                for line in text.lines() {
                    // `some_module/spec/…` — an underscored module name is the
                    // old spelling; workspace crates are `vix-kebab-case`.
                    for (at, _) in line.match_indices("/spec/") {
                        let before = &line[..at];
                        let name: String = before
                            .chars()
                            .rev()
                            .take_while(|c| c.is_alphanumeric() || *c == '_')
                            .collect();
                        if name.contains('_') {
                            let name: String = name.chars().rev().collect();
                            hits.push(format!("{}: {name}/spec/", path.display()));
                        }
                    }
                    if line.contains("Subcrate ") || line.contains("subcrate ") {
                        hits.push(format!("{}: subcrate", path.display()));
                    }
                }
            }
        }
    }
    // Repository-relative (this test's package lives in `tui/`).
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap_or_else(|| Path::new("."));
    let mut hits = Vec::new();
    walk(&root.join("spec"), &mut hits);
    walk(&root.join("crates"), &mut hits);
    hits.sort();
    hits.dedup();
    assert!(
        hits.is_empty(),
        "specs name crates by a pre-workspace path:\n{}",
        hits.join("\n")
    );
}

#[test]
fn recent_locations_chooser_lists_and_jumps() {
    let dir = unique_dir("locations");
    let file = dir.join("g.txt");
    let body: String = (1..=40).map(|i| format!("L{i}\n")).collect();
    fs::write(&file, body).unwrap();
    let mut app = app_at(&dir);
    app.open_initial(&file);

    // Make two jumps so the position history has several entries.
    app.run_action("tools.palette");
    for c in ":12".chars() {
        app.on_key(key(c));
    }
    app.on_key(keycode(KeyCode::Enter));
    app.run_action("tools.palette");
    for c in ":30".chars() {
        app.on_key(key(c));
    }
    app.on_key(keycode(KeyCode::Enter));
    assert_eq!(app.editor.cursor_1based().0, 30);

    // Alt+J opens the recent-locations chooser, most-recent first.
    app.on_key(KeyEvent::new(KeyCode::Char('j'), KeyModifiers::ALT));
    draw_frame(&mut app, 120, 40);
    draw_frame(&mut app, 50, 16);
    let lc = app.chooser.location().expect("location chooser opens");
    assert!(
        lc.entries.len() >= 2,
        "history has multiple locations: {}",
        lc.entries.len()
    );
    assert_eq!(lc.entries[0].line, 30, "most recent location first");

    // Move the cursor away, then jump to the second entry from the chooser.
    let target = app.chooser.location().unwrap().entries[1].line;
    app.on_key(keycode(KeyCode::Down));
    app.on_key(keycode(KeyCode::Enter));
    assert!(app.chooser.location().is_none(), "Enter closes the chooser");
    assert_eq!(
        app.editor.cursor_1based().0,
        target,
        "jumped to the chosen location"
    );

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn recent_locations_empty_history_reports_status() {
    let dir = unique_dir("locations-empty");
    let file = dir.join("g.txt");
    fs::write(&file, "one\ntwo\n").unwrap();
    let mut app = app_at(&dir);
    app.open_initial(&file);
    app.run_action("nav.recent_locations");
    assert!(
        app.chooser.location().is_none(),
        "no chooser without history"
    );
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn open_recent_records_dedups_and_reopens() {
    let dir = unique_dir("recent");
    fs::write(dir.join("a.txt"), "aaa").unwrap();
    fs::write(dir.join("b.txt"), "bbb").unwrap();
    let mut app = app_at(&dir);
    assert_eq!(app.settings.recent_files, [] as [std::string::String; 0]);

    app.open_initial(&dir.join("a.txt"));
    app.open_initial(&dir.join("b.txt"));
    assert_eq!(app.settings.recent_files.len(), 2);
    assert!(
        app.settings.recent_files[0].ends_with("b.txt"),
        "most-recent first"
    );
    assert!(app.settings.recent_files[1].ends_with("a.txt"));

    // Reopening a recorded file moves it to the front without duplicating.
    app.open_initial(&dir.join("a.txt"));
    assert_eq!(app.settings.recent_files.len(), 2, "deduped");
    assert!(app.settings.recent_files[0].ends_with("a.txt"));

    // The chooser lists the entries; Down + Enter opens the second.
    app.run_action("file.open_recent");
    assert_eq!(app.chooser.recent().unwrap().entries.len(), 2);
    app.on_key(keycode(KeyCode::Down));
    app.on_key(keycode(KeyCode::Enter));
    assert!(
        app.chooser.recent().is_none(),
        "Enter opens and closes the chooser"
    );
    let open = app.editor.active_tab().unwrap().path.clone().unwrap();
    assert!(
        open.ends_with("b.txt"),
        "opened the highlighted recent file"
    );

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn goto_workspace_symbol_finds_symbols_across_files_and_jumps() {
    let dir = unique_dir("wssymbols");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("a.rs"), "fn alpha() {}\nstruct Widget {}\n").unwrap();
    fs::write(dir.join("b.rs"), "fn beta() {}\nfn widget_helper() {}\n").unwrap();
    let mut app = app_at(&dir);
    // Start on an empty buffer (no file open) to prove it searches the workspace.
    app.run_action("nav.goto_workspace_symbol");
    let p = app.palette.as_ref().expect("palette open");
    assert!(
        matches!(p.mode(), vix::palette::Mode::WorkspaceSymbols),
        "@@ enters workspace-symbols mode"
    );
    assert!(p.entries.is_empty(), "empty query lists nothing");

    // Query "widget" should match Widget (a.rs) and widget_helper (b.rs).
    for c in "widget".chars() {
        app.on_key(key(c));
    }
    let p = app.palette.as_ref().unwrap();
    assert_eq!(p.entries.len(), 2, "two matches across files");

    // Accept the first match and confirm a file opened (the symbol lives in a
    // file that was not open before).
    app.on_key(keycode(KeyCode::Enter));
    assert!(
        app.palette.is_none(),
        "Enter accepts and closes the palette"
    );
    assert!(
        app.editor
            .active_tab()
            .and_then(|t| t.path.as_ref())
            .is_some(),
        "a file opened"
    );

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn open_recent_empty_shows_status_only() {
    let mut app = app_at(Path::new("."));
    assert_eq!(app.settings.recent_files, [] as [std::string::String; 0]);
    app.run_action("file.open_recent");
    assert!(
        app.chooser.recent().is_none(),
        "no chooser when there are no recent files"
    );
}

#[test]
fn click_recent_row_opens_file() {
    let dir = unique_dir("recentclick");
    fs::write(dir.join("c.txt"), "ccc").unwrap();
    let mut app = app_at(&dir);
    app.open_initial(&dir.join("c.txt"));
    app.run_action("file.open_recent");
    // The list rect is normally recorded during render; set it directly.
    app.layout.chooser = Rect::new(10, 5, 34, 1);
    app.on_mouse(click(12, 5));
    assert!(
        app.chooser.recent().is_none(),
        "a click opens and closes the chooser"
    );
    let open = app.editor.active_tab().unwrap().path.clone().unwrap();
    assert!(open.ends_with("c.txt"));
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn workspace_dock_search_regex_and_case_toggles() {
    let dir = unique_dir("dockre");
    fs::write(dir.join("a.txt"), "foo123\nFOObar\nbaz\n").unwrap();
    let mut app = app_at(&dir);

    // Regex search `fo+\d` (Alt+R) → matches foo123 on line 1 only.
    app.run_action("search.workspace_dock");
    app.on_key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::ALT));
    assert!(app.prompt.as_ref().unwrap().regex, "Alt+R turned regex on");
    for c in r"fo+\d".chars() {
        app.on_key(key(c));
    }
    app.on_key(keycode(KeyCode::Enter));
    let out = app.bottom_dock.lines.join("\n");
    assert!(out.contains("a.txt:1:1:"), "regex matched foo123: {out:?}");
    assert!(out.contains("[1 matches in 1 files]"), "one hit: {out:?}");

    // Case-sensitive literal `FOO` (Alt+C) → matches line 2 (FOObar) only.
    app.bottom_dock.clear();
    app.run_action("search.workspace_dock");
    app.on_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::ALT));
    for c in "FOO".chars() {
        app.on_key(key(c));
    }
    app.on_key(keycode(KeyCode::Enter));
    let out2 = app.bottom_dock.lines.join("\n");
    assert!(
        out2.contains("a.txt:2:1:"),
        "case-sensitive FOO matched line 2: {out2:?}"
    );
    assert!(
        out2.contains("[1 matches in 1 files]"),
        "only the uppercase hit: {out2:?}"
    );

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn search_in_workspace_to_dock_lists_and_jumps() {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    let dir = unique_dir("searchdock");
    fs::write(dir.join("a.txt"), "one\n 界💡e\u{301} NEEDLE here\nthree\n").unwrap();
    fs::write(dir.join("b.txt"), "nothing\n").unwrap();
    let mut app = app_at(&dir);

    app.run_action("search.workspace_dock");
    assert!(app.prompt.is_some(), "opens a search prompt");
    for c in "NEEDLE".chars() {
        app.on_key(key(c));
    }
    app.on_key(keycode(KeyCode::Enter));

    assert!(
        app.visible.contains(vix::app::Visible::BOTTOM_DOCK),
        "shows the dock"
    );
    let out = app.bottom_dock.lines.join("\n");
    assert!(
        out.contains("a.txt:2:7:"),
        "lists the hit as path:line:col: {out:?}"
    );
    assert!(
        out.contains("NEEDLE here"),
        "includes the matched text: {out:?}"
    );
    assert!(
        out.contains("[1 matches in 1 files]"),
        "summary line: {out:?}"
    );

    // Render to record the dock rect, then click the hit (2nd content row).
    let mut term = Terminal::new(TestBackend::new(80, 24)).unwrap();
    term.draw(|f| vix::ui::draw(&mut app, f)).unwrap();
    let r = app.layout.bottom_dock;
    app.on_mouse(click(r.x + 1, r.y + 2));
    assert_eq!(
        app.editor.active_tab().unwrap().cursor_1based(),
        (2, 7),
        "jumps to the first character of the match"
    );

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn workspace_search_finds_matches_across_files() {
    let dir = unique_dir("psearch");
    fs::write(dir.join("a.txt"), "界💡 beta\n界💡 beta gamma\n").unwrap();
    fs::write(dir.join("b.txt"), "界💡 beta\n").unwrap();
    let mut app = app_at(&dir);

    app.run_action("search.workspace");
    for c in "beta".chars() {
        app.on_key(key(c));
    }
    app.wait_for_workspace_search();
    let ps = app.workspace_search.as_ref().unwrap();
    assert_eq!(ps.hits.len(), 3, "two in a.txt, one in b.txt");
    let expected = ps.selected_hit().unwrap();
    let expected_name = expected.path.file_name().unwrap().to_owned();
    let expected_line = expected.line;

    // Enter opens the selected match and jumps to it.
    app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(app.workspace_search.is_none());
    let tab = app.editor.active_tab().unwrap();
    assert!(tab.path.as_ref().unwrap().ends_with(&expected_name));
    assert_eq!(app.editor.cursor_1based(), (expected_line, 4));

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn workspace_search_include_path_filter_narrows_results() {
    let dir = unique_dir("psfilter");
    fs::write(dir.join("a.rs"), "needle here\n").unwrap();
    fs::write(dir.join("b.txt"), "needle here\n").unwrap();
    let mut app = app_at(&dir);

    app.run_action("search.workspace");
    for c in "needle".chars() {
        app.on_key(key(c));
    }
    app.wait_for_workspace_search();
    // Both files match before filtering.
    assert_eq!(app.workspace_search.as_ref().unwrap().hits.len(), 2);

    // Tab to the Include-path field and restrict to .rs files.
    app.on_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
    for c in r"\.rs$".chars() {
        app.on_key(key(c));
    }
    app.wait_for_workspace_search();
    let hits = &app.workspace_search.as_ref().unwrap().hits;
    assert_eq!(hits.len(), 1, "only the .rs file remains");
    assert!(hits[0].path.to_string_lossy().ends_with("a.rs"));

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn workspace_search_exclude_path_filter_drops_results() {
    let dir = unique_dir("psexclude");
    fs::write(dir.join("a.rs"), "needle here\n").unwrap();
    fs::write(dir.join("b.txt"), "needle here\n").unwrap();
    let mut app = app_at(&dir);

    app.run_action("search.workspace");
    for c in "needle".chars() {
        app.on_key(key(c));
    }
    // Tab twice (query → include → exclude) and exclude .txt files.
    app.on_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
    app.on_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
    for c in r"\.txt$".chars() {
        app.on_key(key(c));
    }
    app.wait_for_workspace_search();
    let hits = &app.workspace_search.as_ref().unwrap().hits;
    assert_eq!(hits.len(), 1, "the .txt file is excluded");
    assert!(hits[0].path.to_string_lossy().ends_with("a.rs"));

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn workspace_replace_rewrites_files() {
    let dir = unique_dir("preplace");
    fs::write(dir.join("a.txt"), "beta and beta\n").unwrap();
    fs::write(dir.join("b.txt"), "gamma beta\n").unwrap();
    let mut app = app_at(&dir);

    app.run_action("search.workspace_replace");
    for c in "beta".chars() {
        app.on_key(key(c));
    }
    app.on_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)); // to replace field
    for c in "ZZ".chars() {
        app.on_key(key(c));
    }
    app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)); // preview replace
    // Nothing is written until the preview is confirmed.
    assert_eq!(
        fs::read_to_string(dir.join("a.txt")).unwrap(),
        "beta and beta\n"
    );
    app.on_key(key('y')); // confirm: apply across the workspace

    let a = fs::read_to_string(dir.join("a.txt")).unwrap();
    let b = fs::read_to_string(dir.join("b.txt")).unwrap();
    assert_eq!(a, "ZZ and ZZ\n");
    assert_eq!(b, "gamma ZZ\n");

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn wgrep_alt_e_opens_results_as_an_editable_buffer() {
    let dir = unique_dir("wgrep-open");
    fs::write(dir.join("a.txt"), "needle here\n").unwrap();
    let mut app = app_at(&dir);

    app.run_action("search.workspace");
    for c in "needle".chars() {
        app.on_key(key(c));
    }
    app.wait_for_workspace_search();
    assert_eq!(app.workspace_search.as_ref().unwrap().hits.len(), 1);

    app.on_key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::ALT));

    assert!(
        app.workspace_search.is_none(),
        "the search panel closes when the results buffer opens"
    );
    let content = app.editor.active_tab().unwrap().text();
    assert!(
        content.contains("a.txt:1: needle here"),
        "buffer content: {content:?}"
    );

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn wgrep_editing_a_line_and_saving_rewrites_only_that_line() {
    let dir = unique_dir("wgrep-edit");
    fs::write(dir.join("a.txt"), "keep this\nneedle line\nkeep this too\n").unwrap();
    let mut app = app_at(&dir);

    app.run_action("search.workspace");
    for c in "needle".chars() {
        app.on_key(key(c));
    }
    app.on_key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::ALT));
    let content = app.editor.active_tab().unwrap().text();

    // Move the cursor to the end of the buffer's (only) line and append text.
    let end = content.trim_end().len();
    app.editor.active_tab_mut().unwrap().editor.set_cursor(end);
    for c in " EDITED".chars() {
        app.on_key(key(c));
    }

    app.run_action("file.save");
    draw_frame(&mut app, 120, 40);
    draw_frame(&mut app, 50, 16);
    let wc = app.wgrep_confirm.as_ref().expect("apply-confirm opened");
    assert_eq!(wc.replaced, 1);
    assert_eq!(wc.plan.len(), 1);
    // Nothing is written until the preview is confirmed.
    assert_eq!(
        fs::read_to_string(dir.join("a.txt")).unwrap(),
        "keep this\nneedle line\nkeep this too\n"
    );

    app.on_key(key('y'));

    assert_eq!(
        fs::read_to_string(dir.join("a.txt")).unwrap(),
        "keep this\nneedle line EDITED\nkeep this too\n"
    );
    assert!(app.wgrep_confirm.is_none());

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn wgrep_deleting_a_line_skips_that_hit_entirely() {
    let dir = unique_dir("wgrep-delete");
    fs::write(dir.join("a.txt"), "needle one\n").unwrap();
    fs::write(dir.join("b.txt"), "needle two\n").unwrap();
    let mut app = app_at(&dir);

    app.run_action("search.workspace");
    for c in "needle".chars() {
        app.on_key(key(c));
    }
    app.wait_for_workspace_search();
    assert_eq!(app.workspace_search.as_ref().unwrap().hits.len(), 2);
    app.on_key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::ALT));

    // "Delete a line" by retyping the buffer with only one of the two
    // surviving, verbatim (not edited).
    let content = app.editor.active_tab().unwrap().text();
    let surviving = content
        .lines()
        .find(|l| l.contains("a.txt"))
        .unwrap()
        .to_string();
    app.editor
        .active_tab_mut()
        .unwrap()
        .editor
        .set_content(&surviving);

    app.run_action("file.save");

    // The kept line was never *edited*, so nothing needs writing at all --
    // neither file changes, including the one whose hit was dropped.
    assert!(
        app.wgrep_confirm.is_none(),
        "no textual edits were made to any surviving line"
    );
    assert_eq!(
        fs::read_to_string(dir.join("a.txt")).unwrap(),
        "needle one\n"
    );
    assert_eq!(
        fs::read_to_string(dir.join("b.txt")).unwrap(),
        "needle two\n"
    );

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn wgrep_saving_with_no_edits_is_a_no_op() {
    let dir = unique_dir("wgrep-noop");
    fs::write(dir.join("a.txt"), "needle here\n").unwrap();
    let mut app = app_at(&dir);

    app.run_action("search.workspace");
    for c in "needle".chars() {
        app.on_key(key(c));
    }
    app.on_key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::ALT));
    app.status.clear();

    app.run_action("file.save");

    assert!(app.wgrep_confirm.is_none());
    assert!(!app.status.is_empty(), "reports there's nothing to apply");
    assert_eq!(
        fs::read_to_string(dir.join("a.txt")).unwrap(),
        "needle here\n"
    );

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn wgrep_alt_e_is_a_no_op_for_static_results() {
    let dir = unique_dir("wgrep-static");
    fs::write(dir.join("a.txt"), "// TODO: fix this\n").unwrap();
    let mut app = app_at(&dir);

    // Warm the file index as a side effect of a normal workspace search,
    // then close it before the actual (static-results) panel under test.
    app.run_action("search.workspace");
    app.workspace_search = None;
    app.run_action("tools.todo_finder");
    assert!(
        app.workspace_search
            .as_ref()
            .is_some_and(|p| !p.hits.is_empty())
    );

    app.on_key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::ALT));

    assert!(
        app.workspace_search.is_some(),
        "Alt+E is a no-op on a static-results list (go-to-definition, TODOs, …)"
    );

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn ctrl_shift_f_opens_workspace_search() {
    let mut app = app_at(Path::new("."));
    app.on_key(KeyEvent::new(
        KeyCode::Char('f'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    ));
    assert!(
        app.workspace_search.is_some(),
        "Ctrl+Shift+F opens workspace search"
    );
}

#[test]
fn recent_files_max_caps_the_list() {
    let dir = unique_dir("recentmax");
    let mut app = app_at(&dir);
    app.settings.recent_files_max = 2;
    for name in ["a.txt", "b.txt", "c.txt"] {
        let p = dir.join(name);
        fs::write(&p, "x\n").unwrap();
        app.open_initial(&p);
    }
    assert_eq!(
        app.settings.recent_files.len(),
        2,
        "kept only recent_files_max entries"
    );
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn session_snapshot_and_restore_round_trip() {
    let dir = unique_dir("session");
    let a = dir.join("a.txt");
    let b = dir.join("b.txt");
    fs::write(&a, "alpha\nbeta\ngamma\n").unwrap();
    fs::write(&b, "one\ntwo\n").unwrap();

    // Open two files, focus the second, move its cursor, then snapshot.
    let mut app = app_at(&dir);
    app.open_initial(&a);
    app.open_initial(&b);
    app.run_action("cursor_down"); // line 2 of b.txt
    app.run_action("cursor_right");
    let snap = app.workspace_session();
    assert_eq!(snap.files.len(), 2, "both files captured");
    assert_eq!(snap.active, 1, "second file is focused");
    let saved_cursor = snap.cursors[1];
    assert!(saved_cursor > 0, "cursor offset captured: {saved_cursor}");

    // A fresh app at the same root restores the snapshot.
    let mut restored = app_at(&dir);
    let opened = restored.apply_session(&snap);
    assert_eq!(opened, 2, "both files reopened");
    assert_eq!(restored.editor.tabs.len(), 2, "blank buffer dropped");
    assert_eq!(restored.editor.active, 1, "focus restored");
    let tab = restored.editor.active_tab().unwrap();
    assert_eq!(tab.editor.get_cursor(), saved_cursor, "cursor restored");

    fs::remove_dir_all(&dir).ok();
}

/// T662: files under an `ephemeral_paths` glob (default `**/.git/**`) are
/// never recorded in the session.
#[test]
fn session_skips_ephemeral_paths() {
    let dir = unique_dir("session-ephemeral");
    let msg = dir.join(".git/COMMIT_EDITMSG");
    let a = dir.join("a.txt");
    fs::create_dir_all(msg.parent().unwrap()).unwrap();
    fs::write(&msg, "fix: x\n").unwrap();
    fs::write(&a, "alpha\n").unwrap();

    let mut app = app_at(&dir);
    app.open_initial(&a);
    app.open_initial(&msg);
    let snap = app.workspace_session();
    assert_eq!(
        snap.files.len(),
        1,
        "only a.txt is recorded: {:?}",
        snap.files
    );
    assert!(snap.files[0].ends_with("a.txt"));

    fs::remove_dir_all(&dir).ok();
}

/// T662: a file under a `read_only_paths` glob opens locked, and View →
/// Read Only unlocks it.
#[test]
fn read_only_paths_open_locked_until_toggled() {
    let dir = unique_dir("read-only-paths");
    let dep = dir.join("node_modules/pkg/index.js");
    fs::create_dir_all(dep.parent().unwrap()).unwrap();
    fs::write(&dep, "module.exports = 1;\n").unwrap();

    let mut app = app_at(&dir);
    app.open_initial(&dep);
    assert!(app.editor.active_tab().unwrap().read_only);
    type_str(&mut app, "x");
    assert_eq!(
        app.editor.active_tab().unwrap().text(),
        "module.exports = 1;\n"
    );
    app.run_action("view.read_only");
    assert!(!app.editor.active_tab().unwrap().read_only);

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn session_restores_scroll_offset() {
    let dir = unique_dir("session-scroll");
    let a = dir.join("long.txt");
    let body: String = (0..200).map(|i| format!("line {i}\n")).collect();
    fs::write(&a, &body).unwrap();

    let mut app = app_at(&dir);
    app.open_initial(&a);
    if let Some(t) = app.editor.active_tab_mut() {
        t.editor.set_offset_y(120);
    }
    let snap = app.workspace_session();
    assert_eq!(
        snap.scrolls.first().copied(),
        Some(120),
        "scroll offset captured"
    );

    let mut restored = app_at(&dir);
    assert_eq!(restored.apply_session(&snap), 1);
    let tab = restored.editor.active_tab().unwrap();
    assert_eq!(tab.editor.get_offset_y(), 120, "scroll offset restored");

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn session_apply_skips_missing_files() {
    let dir = unique_dir("session-missing");
    fs::create_dir_all(&dir).unwrap();
    let ws = vix::session::WorkspaceSession {
        root: dir.to_string_lossy().into_owned(),
        files: vec![dir.join("gone.txt").to_string_lossy().into_owned()],
        active: 0,
        cursors: vec![0],
        ..Default::default()
    };
    let mut app = app_at(&dir);
    let opened = app.apply_session(&ws);
    assert_eq!(opened, 0, "missing file is skipped");
    // The blank untitled buffer is left intact when nothing reopened.
    assert_eq!(app.editor.tabs.len(), 1);
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn workspace_dashboard_opens_counts_files_and_closes() {
    let dir = unique_dir("dashboard");
    fs::write(dir.join("a.txt"), "x\n").unwrap();
    fs::write(dir.join("b.txt"), "y\n").unwrap();
    let mut app = app_at(&dir);

    app.run_action("tools.dashboard");
    assert!(app.dashboard.is_some(), "Tools → Workspace Dashboard opens");
    assert!(
        !app.dashboard.as_ref().unwrap().folder.is_empty(),
        "folder is shown immediately"
    );

    // Wait (bounded) for the async file-count and disk-usage metrics to
    // arrive.
    wait_until(
        &mut app,
        App::poll_dashboard,
        |a| {
            a.dashboard
                .as_ref()
                .is_some_and(|d| d.file_count.is_some() && d.disk_usage.is_some())
        },
        std::time::Duration::from_secs(10),
    );
    assert_eq!(
        app.dashboard.as_ref().unwrap().file_count,
        Some(2),
        "counted the two files"
    );
    // Run H, T549: a pure-Rust recursive sum replaced shelling out to `du`
    // (unavailable on stock Windows), formatted via the same `human_bytes`
    // the rest of the app uses -- the two files are 2 bytes each, well under
    // 1 KiB, so this should read as a plain byte count.
    let disk_usage = app.dashboard.as_ref().unwrap().disk_usage.clone();
    assert_eq!(
        disk_usage.as_deref(),
        Some("4 B"),
        "summed the two 2-byte files directly, no shell-out"
    );

    app.on_key(keycode(KeyCode::Esc));
    assert!(app.dashboard.is_none(), "Esc closes the dashboard");
    fs::remove_dir_all(&dir).ok();
}

// ----- T653: editable results / Replace in Files write safety --------------

/// Open the editable results for `needle` and append `suffix` to its first
/// (only) line.
fn wgrep_append(app: &mut App, needle: &str, suffix: &str) {
    app.run_action("search.workspace");
    for c in needle.chars() {
        app.on_key(key(c));
    }
    app.on_key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::ALT));
    let content = app.editor.active_tab().unwrap().text();
    let end = content.lines().next().unwrap().chars().count();
    app.editor.active_tab_mut().unwrap().editor.set_cursor(end);
    for c in suffix.chars() {
        app.on_key(key(c));
    }
}

/// Run Replace in Files for `find` → `with` and confirm it.
fn replace_in_files(app: &mut App, find: &str, with: &str) {
    app.run_action("search.workspace_replace");
    for c in find.chars() {
        app.on_key(key(c));
    }
    app.on_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
    for c in with.chars() {
        app.on_key(key(c));
    }
    app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    app.on_key(key('y'));
}

#[test]
fn wgrep_skips_a_line_that_changed_on_disk_after_the_search() {
    let dir = unique_dir("wgrep-drift");
    fs::write(dir.join("a.txt"), "keep\nneedle line\n").unwrap();
    let mut app = app_at(&dir);
    wgrep_append(&mut app, "needle", " EDITED");

    // The file changes under the results buffer: line 2 is now other text.
    fs::write(dir.join("a.txt"), "inserted\nkeep\nneedle line\n").unwrap();
    app.run_action("file.save");

    assert!(app.wgrep_confirm.is_none(), "nothing safe left to write");
    assert_eq!(
        fs::read_to_string(dir.join("a.txt")).unwrap(),
        "inserted\nkeep\nneedle line\n"
    );
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn wgrep_keeps_crlf_line_endings_and_a_missing_final_newline() {
    let dir = unique_dir("wgrep-crlf");
    fs::write(dir.join("a.txt"), "keep\r\n    needle line\r\nlast").unwrap();
    let mut app = app_at(&dir);
    wgrep_append(&mut app, "needle", " EDITED");
    app.run_action("file.save");
    app.on_key(key('y'));

    assert_eq!(
        fs::read_to_string(dir.join("a.txt")).unwrap(),
        "keep\r\n    needle line EDITED\r\nlast"
    );
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn wgrep_refuses_a_file_open_in_a_read_only_tab() {
    let dir = unique_dir("wgrep-ro");
    fs::write(dir.join("a.txt"), "needle line\n").unwrap();
    let mut app = app_at(&dir);
    app.editor.open(&dir.join("a.txt"), false).unwrap();
    app.editor.active_tab_mut().unwrap().read_only = true;
    wgrep_append(&mut app, "needle", " EDITED");
    app.run_action("file.save");
    app.on_key(key('y'));

    assert_eq!(
        fs::read_to_string(dir.join("a.txt")).unwrap(),
        "needle line\n"
    );
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn replace_in_files_refuses_a_file_open_in_a_read_only_tab() {
    let dir = unique_dir("preplace-ro");
    fs::write(dir.join("a.txt"), "beta\n").unwrap();
    fs::write(dir.join("b.txt"), "beta\n").unwrap();
    let mut app = app_at(&dir);
    app.editor.open(&dir.join("a.txt"), false).unwrap();
    app.editor.active_tab_mut().unwrap().read_only = true;
    replace_in_files(&mut app, "beta", "ZZ");

    assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "beta\n");
    assert_eq!(fs::read_to_string(dir.join("b.txt")).unwrap(), "ZZ\n");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn replace_in_files_changes_a_dirty_open_tab_in_its_buffer_only() {
    let dir = unique_dir("preplace-dirty");
    fs::write(dir.join("a.txt"), "beta\n").unwrap();
    let mut app = app_at(&dir);
    app.editor.open(&dir.join("a.txt"), false).unwrap();
    {
        let tab = app.editor.active_tab_mut().unwrap();
        tab.editor.set_content("beta\nunsaved work\n");
        tab.dirty = true;
    }
    replace_in_files(&mut app, "beta", "ZZ");

    // Disk is untouched: writing would also have saved "unsaved work".
    assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "beta\n");
    let canon = dunce::canonicalize(dir.join("a.txt")).unwrap();
    let tab = app
        .editor
        .tabs
        .iter()
        .find(|t| t.path.as_deref() == Some(canon.as_path()))
        .unwrap();
    assert_eq!(tab.text(), "ZZ\nunsaved work\n");
    assert!(tab.dirty, "the buffer still has unsaved edits");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn replace_in_files_keeps_crlf_line_endings() {
    let dir = unique_dir("preplace-crlf");
    fs::write(dir.join("a.txt"), "beta\r\ngamma beta\r\n").unwrap();
    let mut app = app_at(&dir);
    replace_in_files(&mut app, "beta", "ZZ");
    assert_eq!(
        fs::read_to_string(dir.join("a.txt")).unwrap(),
        "ZZ\r\ngamma ZZ\r\n"
    );
    fs::remove_dir_all(&dir).ok();
}

/// **File → Switch Project…** lists the other workspaces this session file
/// remembers (here, one quit a moment ago) and draws them.
#[test]
fn switch_project_lists_a_workspace_quit_earlier() {
    let session = isolated_session_path();
    let first = unique_dir("switch-first");
    let second = unique_dir("switch-second");
    fs::write(first.join("a.txt"), "a\n").unwrap();
    let mut app = App::new(first.clone(), Settings::default()).with_session_path(session.clone());
    app.open_initial(&first.join("a.txt"));
    app.run_action("file.quit");
    assert!(app.flags.contains(AppFlags::SHOULD_QUIT));
    // What the binary does once the loop ends: save the session.
    app.on_exit();

    let mut app = App::new(second.clone(), Settings::default()).with_session_path(session.clone());
    app.run_action("file.switch_project");
    assert!(
        app.chooser.workspace().is_some(),
        "the chooser opens: {}",
        app.status
    );
    let screen = draw_frame(&mut app, 120, 40);
    assert!(screen.contains("switch-first"), "{screen}");
    draw_frame(&mut app, 50, 16);
    app.on_key(esc());
    assert!(app.chooser.workspace().is_none());

    fs::remove_file(&session).ok();
    fs::remove_dir_all(&first).ok();
    fs::remove_dir_all(&second).ok();
}

/// The panel's keys: arrows move the highlight, Tab switches fields, the Alt
/// options toggle and search again, and Esc closes it (the search is kept).
#[test]
fn workspace_search_panel_keys_navigate_and_toggle_options() {
    let dir = unique_dir("pskeys");
    fs::write(dir.join("a.txt"), "Beta\nbeta\nbeta\n").unwrap();
    let mut app = app_at(&dir);
    app.run_action("search.workspace");
    type_str(&mut app, "beta");
    app.wait_for_workspace_search();
    assert_eq!(app.workspace_search.as_ref().unwrap().hits.len(), 3);

    app.on_key(keycode(KeyCode::Down));
    app.on_key(keycode(KeyCode::Down));
    assert_eq!(app.workspace_search.as_ref().unwrap().selected, 2);
    app.on_key(keycode(KeyCode::Up));
    assert_eq!(app.workspace_search.as_ref().unwrap().selected, 1);

    // Alt+C: case-sensitive drops the capitalised hit; Alt+C again restores it.
    app.on_key(alt(KeyCode::Char('c')));
    app.wait_for_workspace_search();
    assert_eq!(app.workspace_search.as_ref().unwrap().hits.len(), 2);
    app.on_key(alt(KeyCode::Char('c')));
    app.wait_for_workspace_search();
    assert_eq!(app.workspace_search.as_ref().unwrap().hits.len(), 3);
    // Alt+R: regex mode on and off; an unbound Alt letter just searches again.
    app.on_key(alt(KeyCode::Char('r')));
    assert!(
        app.workspace_search
            .as_ref()
            .unwrap()
            .flags
            .contains(WorkspaceFlags::REGEX)
    );
    app.on_key(alt(KeyCode::Char('r')));
    app.on_key(alt(KeyCode::Char('z')));
    app.wait_for_workspace_search();
    assert_eq!(app.workspace_search.as_ref().unwrap().hits.len(), 3);

    // Tab moves to the next field; typing there edits it.
    let first = app.workspace_search.as_ref().unwrap().field;
    app.on_key(keycode(KeyCode::Tab));
    assert_ne!(app.workspace_search.as_ref().unwrap().field, first);
    app.on_key(keycode(KeyCode::Backspace));

    app.on_key(esc());
    assert!(app.workspace_search.is_none(), "Esc closes the panel");
    fs::remove_dir_all(&dir).ok();
}

/// Alt+H turns on replace mode (focusing the replacement field); Enter there,
/// or Alt+Enter, plans a replace in every file and asks for confirmation.
#[test]
fn workspace_search_replace_mode_plans_a_confirmed_replace_everywhere() {
    let dir = unique_dir("psreplace");
    fs::write(dir.join("a.txt"), "needle one\n").unwrap();
    fs::write(dir.join("b.txt"), "needle two\n").unwrap();
    let mut app = app_at(&dir);
    app.run_action("search.workspace");
    type_str(&mut app, "needle");
    app.on_key(alt(KeyCode::Char('h')));
    let ps = app.workspace_search.as_ref().unwrap();
    assert!(ps.flags.contains(WorkspaceFlags::REPLACING));
    assert_eq!(format!("{:?}", ps.field), "Replace");
    type_str(&mut app, "thread");
    assert_eq!(
        app.workspace_search.as_ref().unwrap().replace,
        "thread",
        "typing goes to the replacement"
    );
    app.on_key(keycode(KeyCode::Enter));
    assert!(
        app.replace_confirm.is_some(),
        "the plan awaits confirmation"
    );
    assert_eq!(
        fs::read_to_string(dir.join("a.txt")).unwrap(),
        "needle one\n",
        "nothing is written before confirming"
    );
    app.on_key(keycode(KeyCode::Enter));
    assert_eq!(
        fs::read_to_string(dir.join("a.txt")).unwrap(),
        "thread one\n"
    );
    assert_eq!(
        fs::read_to_string(dir.join("b.txt")).unwrap(),
        "thread two\n"
    );

    // Alt+H again leaves replace mode and returns to the query field.
    app.on_key(alt(KeyCode::Char('h')));
    let ps = app.workspace_search.as_ref().unwrap();
    assert!(!ps.flags.contains(WorkspaceFlags::REPLACING));
    assert_eq!(format!("{:?}", ps.field), "Query");
    fs::remove_dir_all(&dir).ok();
}

/// Alt+I hands the search on to the dock; with no query it asks for one.
#[test]
fn workspace_search_alt_i_continues_in_the_dock_or_asks() {
    let dir = unique_dir("psdock");
    fs::write(dir.join("a.txt"), "needle\n").unwrap();
    let mut app = app_at(&dir);
    app.run_action("search.workspace");
    app.on_key(alt(KeyCode::Char('i')));
    assert!(app.workspace_search.is_none());
    assert!(
        matches!(
            app.prompt.as_ref().map(|p| p.kind),
            Some(PromptKind::SearchToDock)
        ),
        "an empty query asks what to search for"
    );
    app.on_key(esc());

    app.run_action("search.workspace");
    type_str(&mut app, "needle");
    app.on_key(alt(KeyCode::Char('i')));
    assert!(app.workspace_search.is_none(), "the panel handed over");
    assert!(app.prompt.is_none());
    fs::remove_dir_all(&dir).ok();
}

// ----- T864: Replace All is bound to the previewed version and scope ----

/// Open Replace in Files for `find` → `with` and stop at the preview.
fn preview_replace_in_files(app: &mut App, find: &str, with: &str) {
    app.run_action("search.workspace_replace");
    type_str(app, find);
    app.on_key(keycode(KeyCode::Tab));
    type_str(app, with);
    app.on_key(keycode(KeyCode::Enter));
}

/// The open tab on `path`, by canonical path.
fn tab_text(app: &App, path: &Path) -> (String, bool) {
    let canon = dunce::canonicalize(path).unwrap();
    let tab = app
        .editor
        .tabs
        .iter()
        .find(|t| t.path.as_deref() == Some(canon.as_path()))
        .unwrap();
    (tab.text(), tab.dirty)
}

/// PQ-01: a file edited on disk after the preview is not overwritten with
/// the text planned from the old version; it is offered again, re-planned
/// from what is there now, while an unchanged file is written as previewed.
#[test]
fn replace_in_files_does_not_clobber_a_file_edited_after_the_preview() {
    let dir = unique_dir("t864-edited");
    fs::write(dir.join("a.txt"), "beta\n").unwrap();
    fs::write(dir.join("b.txt"), "beta\n").unwrap();
    let mut app = app_at(&dir);
    preview_replace_in_files(&mut app, "beta", "Z");
    assert!(app.replace_confirm.is_some());

    fs::write(dir.join("a.txt"), "beta\nsecond line\n").unwrap();
    app.on_key(key('y'));

    assert_eq!(
        fs::read_to_string(dir.join("a.txt")).unwrap(),
        "beta\nsecond line\n",
        "the external edit survives"
    );
    assert_eq!(fs::read_to_string(dir.join("b.txt")).unwrap(), "Z\n");
    let note = t!("status.replaced_in_files", replaced = 1, files = 1).to_string();
    assert_eq!(app.workspace_search.as_ref().unwrap().status, note);

    // The changed file is offered again, planned from its new contents.
    let rc = app.replace_confirm.as_ref().expect("refreshed preview");
    assert_eq!(rc.lines, vec!["a.txt (1)".to_string()]);
    app.on_key(key('y'));
    assert_eq!(
        fs::read_to_string(dir.join("a.txt")).unwrap(),
        "Z\nsecond line\n"
    );
    assert!(app.replace_confirm.is_none());
    fs::remove_dir_all(&dir).ok();
}

/// PQ-01: a file deleted after the preview is not recreated.
#[test]
fn replace_in_files_does_not_recreate_a_file_deleted_after_the_preview() {
    let dir = unique_dir("t864-deleted");
    fs::write(dir.join("a.txt"), "beta\n").unwrap();
    fs::write(dir.join("b.txt"), "beta\n").unwrap();
    let mut app = app_at(&dir);
    preview_replace_in_files(&mut app, "beta", "Z");
    fs::remove_file(dir.join("a.txt")).unwrap();
    app.on_key(key('y'));

    assert!(!dir.join("a.txt").exists(), "the deletion is kept");
    assert_eq!(fs::read_to_string(dir.join("b.txt")).unwrap(), "Z\n");
    assert!(app.replace_confirm.is_none(), "nothing left to review");
    fs::remove_dir_all(&dir).ok();
}

/// PQ-01: a dirty buffer edited again after the preview keeps the user's
/// newer text; its refreshed preview then changes the buffer only.
#[test]
fn replace_in_files_skips_a_dirty_buffer_changed_after_the_preview() {
    let dir = unique_dir("t864-dirty");
    fs::write(dir.join("a.txt"), "beta\n").unwrap();
    let mut app = app_at(&dir);
    app.editor.open(&dir.join("a.txt"), false).unwrap();
    {
        let tab = app.editor.active_tab_mut().unwrap();
        tab.editor.set_content("beta\nunsaved\n");
        tab.dirty = true;
    }
    preview_replace_in_files(&mut app, "beta", "Z");
    {
        let canon = dunce::canonicalize(dir.join("a.txt")).unwrap();
        let tab = app
            .editor
            .tabs
            .iter_mut()
            .find(|t| t.path.as_deref() == Some(canon.as_path()))
            .unwrap();
        tab.editor.set_content("beta\nunsaved, more\n");
    }
    app.on_key(key('y'));

    assert_eq!(
        tab_text(&app, &dir.join("a.txt")),
        ("beta\nunsaved, more\n".to_string(), true)
    );
    assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "beta\n");

    app.on_key(key('y')); // the refreshed preview
    assert_eq!(
        tab_text(&app, &dir.join("a.txt")),
        ("Z\nunsaved, more\n".to_string(), true)
    );
    assert_eq!(
        fs::read_to_string(dir.join("a.txt")).unwrap(),
        "beta\n",
        "a dirty buffer's change stays in memory"
    );
    fs::remove_dir_all(&dir).ok();
}

/// PQ-01: successes and skips in one confirmation; the summary counts only
/// what was actually replaced, from the per-file counts.
#[test]
fn replace_in_files_reports_a_mixture_of_successes_and_skips() {
    let dir = unique_dir("t864-mixed");
    fs::write(dir.join("a.txt"), "beta\n").unwrap(); // read-only tab
    fs::write(dir.join("b.txt"), "beta beta\n").unwrap(); // edited
    fs::write(dir.join("c.txt"), "beta beta beta\n").unwrap(); // control
    fs::write(dir.join("d.txt"), "beta\n").unwrap(); // deleted
    let mut app = app_at(&dir);
    app.editor.open(&dir.join("a.txt"), false).unwrap();
    app.editor.active_tab_mut().unwrap().read_only = true;
    preview_replace_in_files(&mut app, "beta", "Z");
    assert_eq!(app.replace_confirm.as_ref().unwrap().replaced, 7);

    fs::write(dir.join("b.txt"), "other beta beta\n").unwrap();
    fs::remove_file(dir.join("d.txt")).unwrap();
    app.on_key(key('y'));

    assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "beta\n");
    assert_eq!(
        fs::read_to_string(dir.join("b.txt")).unwrap(),
        "other beta beta\n"
    );
    assert_eq!(fs::read_to_string(dir.join("c.txt")).unwrap(), "Z Z Z\n");
    assert!(!dir.join("d.txt").exists());
    let note = t!("status.replaced_in_files", replaced = 3, files = 1).to_string();
    assert_eq!(app.workspace_search.as_ref().unwrap().status, note);
    let rc = app.replace_confirm.as_ref().expect("b.txt offered again");
    assert_eq!(rc.lines, vec!["b.txt (2)".to_string()]);
    app.on_key(esc());
    assert_eq!(
        fs::read_to_string(dir.join("b.txt")).unwrap(),
        "other beta beta\n",
        "cancelling the refreshed preview writes nothing"
    );
    fs::remove_dir_all(&dir).ok();
}

/// PQ-01: editable results are guarded the same way: a file edited
/// elsewhere after the preview is not overwritten with the planned text.
#[test]
fn wgrep_does_not_clobber_a_file_edited_after_the_preview() {
    let dir = unique_dir("t864-wgrep");
    fs::write(dir.join("a.txt"), "keep\nneedle line\n").unwrap();
    let mut app = app_at(&dir);
    wgrep_append(&mut app, "needle", " EDITED");
    app.run_action("file.save");
    assert!(app.wgrep_confirm.is_some());

    fs::write(dir.join("a.txt"), "keep CHANGED\nneedle line\n").unwrap();
    app.on_key(key('y'));
    assert_eq!(
        fs::read_to_string(dir.join("a.txt")).unwrap(),
        "keep CHANGED\nneedle line\n"
    );

    app.on_key(key('y')); // the refreshed preview
    assert_eq!(
        fs::read_to_string(dir.join("a.txt")).unwrap(),
        "keep CHANGED\nneedle line EDITED\n"
    );
    fs::remove_dir_all(&dir).ok();
}

/// PQ-04: two files of 5,001 matching lines each. The panel shows its
/// 5,000-hit cap, but the preview covers both files and all 10,002 changes;
/// cancel writes nothing; a file changed before apply is held back while the
/// other is written in full.
#[test]
fn replace_in_files_scope_is_every_eligible_file_not_the_displayed_hits() {
    let dir = unique_dir("t864-scope");
    let body: String = (0..5001).map(|i| format!("beta {i}\n")).collect();
    fs::write(dir.join("a.txt"), &body).unwrap();
    fs::write(dir.join("b.txt"), &body).unwrap();
    let mut app = app_at(&dir);
    preview_replace_in_files(&mut app, "beta", "Z");

    assert_eq!(
        app.workspace_search.as_ref().unwrap().hits.len(),
        5000,
        "the display is capped"
    );
    let rc = app.replace_confirm.as_ref().expect("preview");
    assert_eq!(rc.replaced, 10_002);
    assert_eq!(
        rc.lines,
        vec!["a.txt (5001)".to_string(), "b.txt (5001)".to_string()]
    );

    app.on_key(esc());
    assert!(app.replace_confirm.is_none());
    assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), body);
    assert_eq!(fs::read_to_string(dir.join("b.txt")).unwrap(), body);

    app.on_key(keycode(KeyCode::Enter)); // preview again from the panel
    assert_eq!(app.replace_confirm.as_ref().unwrap().replaced, 10_002);
    let changed_b = format!("{body}beta again\n");
    fs::write(dir.join("b.txt"), &changed_b).unwrap();
    app.on_key(key('y'));

    let replaced: String = (0..5001).map(|i| format!("Z {i}\n")).collect();
    assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), replaced);
    assert_eq!(fs::read_to_string(dir.join("b.txt")).unwrap(), changed_b);
    let note = t!("status.replaced_in_files", replaced = 5001, files = 1).to_string();
    assert_eq!(app.workspace_search.as_ref().unwrap().status, note);
    let rc = app.replace_confirm.as_ref().expect("b.txt offered again");
    assert_eq!(rc.lines, vec!["b.txt (5002)".to_string()]);
    fs::remove_dir_all(&dir).ok();
}

/// PQ-04: while the file list is incomplete, the preview says so and
/// `y`/Enter refuse; `!` deliberately replaces in the listed files only.
#[test]
fn replace_in_files_needs_a_deliberate_choice_when_the_file_list_is_incomplete() {
    let dir = unique_dir("t864-partial");
    fs::write(dir.join("a.txt"), "beta\n").unwrap();
    let mut app = app_at(&dir);
    app.run_action("search.workspace_replace");
    type_str(&mut app, "beta");
    app.on_key(keycode(KeyCode::Tab));
    type_str(&mut app, "Z");
    app.file_index_state = crate::app::FileIndexState::CutShort;
    app.on_key(keycode(KeyCode::Enter));
    assert!(app.replace_confirm.is_some());
    let screen = draw_frame(&mut app, 120, 30);
    let warning = t!("ui.replace_partial_scope").to_string();
    assert!(
        screen.contains(warning.split(':').next().unwrap()),
        "{screen}"
    );

    app.on_key(key('y'));
    app.on_key(keycode(KeyCode::Enter));
    assert!(app.replace_confirm.is_some(), "y/Enter do not apply");
    assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "beta\n");
    assert_eq!(app.status, warning);

    app.on_key(key('!'));
    assert!(app.replace_confirm.is_none());
    assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "Z\n");
    fs::remove_dir_all(&dir).ok();
}

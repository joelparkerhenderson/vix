//! Round-5 coverage tests targeting uncovered branches in `tui/src/app.rs`,
//! `tui/src/app/*.rs`, and `tui/src/ui/*.rs`.

use ratatui::Terminal;
use ratatui::backend::TestBackend;
#[cfg(feature = "lsp")]
use ratatui::layout::Rect;
use vix_input::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

#[cfg(feature = "git")]
use super::chooser::ChooserSlot;
use super::cov4::{alt, app_at, buffer_with, code, key, temp};
use super::edit_surface::EditSlot;
use super::info_panel::InfoSlot;
use super::{App, AppFlags, Confirm, ConfirmKind, Focus, MacroState};

fn draw_app(app: &mut App, w: u16, h: u16) -> Terminal<TestBackend> {
    let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
    term.draw(|f| crate::ui::draw(app, f)).unwrap();
    term
}

/// The text of a drawn frame, one line per row.
fn screen(term: &Terminal<TestBackend>) -> String {
    let buf = term.backend().buffer();
    (0..buf.area.height)
        .map(|y| {
            (0..buf.area.width)
                .map(|x| buf[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn left_click(col: u16, row: u16) -> MouseEvent {
    MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: col,
        row,
        modifiers: KeyModifiers::NONE,
    }
}

#[test]
fn fhir_bundle_ui_and_mouse_cover_empty_overflow_and_double_click() {
    let dir = temp("cov5-fhir");
    let mut app = app_at(&dir);

    // Empty bundle without `total` covers `info_line` None branch and empty message.
    let empty_json = r#"{"resourceType":"Bundle","type":"searchset","entry":[]}"#;
    let empty_bundle = crate::fhir::parse_bundle(empty_json).unwrap();
    app.fhir_bundle = Some(crate::fhir::BundlePanel::open(empty_bundle));
    let _ = draw_app(&mut app, 80, 12);
    app.fhir_bundle_key(code(KeyCode::Enter)); // no selected entry -> no-op
    app.fhir_bundle_key(key('x')); // unknown key -> no-op

    // Large bundle (> viewport height) covers scrollbar branch, click-select, and
    // second click on highlighted row opening the resource tab.
    let entries: Vec<String> = (1..=12)
        .map(|i| {
            format!(
                r#"{{"resource":{{"resourceType":"Patient","id":"p{i}","name":[{{"family":"Doe{i}"}}]}}}}"#
            )
        })
        .collect();
    let big_json = format!(
        r#"{{"resourceType":"Bundle","type":"searchset","entry":[{}]}}"#,
        entries.join(",")
    );
    let big_bundle = crate::fhir::parse_bundle(&big_json).unwrap();
    app.fhir_bundle = Some(crate::fhir::BundlePanel::open(big_bundle));
    let _ = draw_app(&mut app, 80, 10);
    let r = app.layout.fhir_bundle;
    assert!(r.height > 0);
    // Click outside does nothing.
    app.fhir_bundle_mouse(left_click(0, 0));
    // Click row 1 selects index 1; second click on row 1 opens the JSON tab and closes viewer.
    app.fhir_bundle_mouse(left_click(r.x + 1, r.y + 1));
    assert_eq!(app.fhir_bundle.as_ref().unwrap().selected, 1);
    app.fhir_bundle_mouse(left_click(r.x + 1, r.y + 1));
    assert!(app.fhir_bundle.is_none());
    assert!(
        app.editor
            .active_tab()
            .unwrap()
            .text()
            .contains("\"Patient\"")
    );
}

#[test]
fn crash_report_show_confirm_and_missing_paths() {
    let dir = temp("cov5-crash");
    let mut app = app_at(&dir);

    // Missing file -> status.no_crash_reports.
    app.show_crash_report(&dir.join("missing.txt"));
    assert_eq!(app.status, t!("status.no_crash_reports").to_string());

    // Valid report opens read-only tab + ConfirmKind::ReportCrash.
    let rep = dir.join("crash-20261130T000000Z.txt");
    std::fs::write(&rep, "Vix crash report\nmessage: test\n").unwrap();
    app.show_crash_report(&rep);
    assert_eq!(
        app.confirm.as_ref().map(|c| c.kind),
        Some(ConfirmKind::ReportCrash)
    );
    // Non-matching key is swallowed while keeping confirm open.
    assert!(app.crash_confirm_key(key('x')));
    assert!(app.confirm.is_some());
    // `n` / `Esc` closes confirmation.
    assert!(app.crash_confirm_key(key('n')));
    assert!(app.confirm.is_none());
    // When confirm is absent or another kind, returns false.
    assert!(!app.crash_confirm_key(key('n')));
    app.confirm = Some(Confirm {
        message: "other".into(),
        paths: Vec::new(),
        kind: ConfirmKind::OpenBinary,
    });
    assert!(!app.crash_confirm_key(key('n')));
}

#[cfg(feature = "lsp")]
#[test]
fn lsp_status_keys_mouse_and_progress_elision() {
    let dir = temp("cov5-lsp-status");
    let mut app = app_at(&dir);

    // Closed panel: keys and mouse do nothing.
    app.lsp_status_key(code(KeyCode::Down));
    app.lsp_status_mouse(left_click(5, 5));

    // Open LSP status panel, populate row starts, exercise mouse & navigation keys.
    app.run_action("lsp.status");
    let _ = draw_app(&mut app, 80, 20);
    app.info.lsp_status_mut().unwrap().starts = vec![0, 3, 6];
    app.layout.lsp_status = Rect::new(2, 2, 40, 10);
    let r = app.layout.lsp_status;
    // Non-left mouse event ignored.
    app.lsp_status_mouse(MouseEvent {
        kind: MouseEventKind::Moved,
        column: r.x,
        row: r.y,
        modifiers: KeyModifiers::NONE,
    });
    // Click outside rect ignored.
    app.lsp_status_mouse(left_click(0, 0));
    // Click inside hits `starts.iter().rposition`.
    app.lsp_status_mouse(left_click(r.x, r.y + 3));
    assert_eq!(app.info.lsp_status().unwrap().selected, 1);
    for k in [
        code(KeyCode::Up),
        code(KeyCode::Down),
        code(KeyCode::Home),
        code(KeyCode::End),
        key('r'),
        key('x'),
        key('q'),
    ] {
        app.lsp_status_key(k);
    }
    assert!(app.info.lsp_status().is_none());
}

#[test]
fn large_file_viewer_open_error_and_copy_with_and_without_active_tab() {
    let dir = temp("cov5-lf");
    let mut app = app_at(&dir);

    // Closed viewer: key is a no-op.
    app.large_file_key(key('j'));

    // Nonexistent path logs an error.
    app.open_large_file_viewer(&dir.join("nope.log"));
    assert!(app.large_file.is_none());

    // Open a real file, draw it, and copy a line both with a tab and without any tab.
    let f = dir.join("sample.log");
    std::fs::write(&f, "line one\nline two\n").unwrap();
    app.open_large_file_viewer(&f);
    assert!(app.large_file.is_some());
    let _ = draw_app(&mut app, 80, 12);
    app.large_file_key(key('y'));
    // Copy with no active editor tab falls back to `crate::clipboard::set`.
    app.editor.tabs.clear();
    app.large_file_key(key('y'));
    app.large_file_key(key('q'));
    assert!(app.large_file.is_none());
}

#[test]
fn git_graph_ui_draws_confirm_and_new_branch_footers_and_tags() {
    let dir = temp("cov5-git-graph");
    let mut app = app_at(&dir);
    let commits = vec![vix_git_graph::Commit {
        sha: "abcdef1234567890".to_string(),
        abbrev: "abcdef1".to_string(),
        parents: Vec::new(),
        author: "Alice".to_string(),
        date: "2026-11-30".to_string(),
        subject: "Initial commit".to_string(),
        refs: vec![
            vix_git_graph::RefLabel {
                name: "main".to_string(),
                kind: vix_git_graph::RefKind::Branch,
                is_head: true,
            },
            vix_git_graph::RefLabel {
                name: "v1.0".to_string(),
                kind: vix_git_graph::RefKind::Tag,
                is_head: false,
            },
        ],
    }];
    app.git_graph = Some(vix_git_graph::Panel::new(commits, Vec::new(), true));
    let list = screen(&draw_app(&mut app, 100, 20));
    // The commit row carries its short sha, subject and both ref labels.
    for want in ["abcdef1", "Initial commit", "main", "v1.0"] {
        assert!(list.contains(want), "{want} missing:\n{list}");
    }

    let mut footers = Vec::new();
    app.git_graph.as_mut().unwrap().mode = vix_git_graph::Mode::Confirm {
        action: vix_git_graph::Action::Checkout,
        sha: "abcdef1234567890".to_string(),
    };
    footers.push(screen(&draw_app(&mut app, 100, 20)));

    app.git_graph.as_mut().unwrap().mode = vix_git_graph::Mode::Confirm {
        action: vix_git_graph::Action::CherryPick,
        sha: "abcdef1234567890".to_string(),
    };
    footers.push(screen(&draw_app(&mut app, 100, 20)));

    app.git_graph.as_mut().unwrap().mode = vix_git_graph::Mode::NewBranch {
        sha: "abcdef1234567890".to_string(),
        name: "feat".to_string(),
    };
    footers.push(screen(&draw_app(&mut app, 100, 20)));
    // Each mode draws its own footer: the two confirmations differ from each
    // other, and the new-branch footer shows the name being typed.
    assert_ne!(footers[0], footers[1]);
    assert_ne!(footers[0], list);
    assert!(footers[2].contains("feat"), "{}", footers[2]);
}

#[test]
fn app_rs_lsp_server_down_extras_macros_spellcheck_and_open_preview_errors() {
    let dir = temp("cov5-app-core");
    let mut app = app_at(&dir);

    // `report_lsp_server_down` all 4 arms.
    let before = app.messages.items.len();
    app.report_lsp_server_down(&crate::lsp::LspEvent::ServerNotInstalled {
        language_id: "rust".into(),
        install: "rustup component add rust-analyzer".into(),
    });
    app.report_lsp_server_down(&crate::lsp::LspEvent::ServerCrashed("python".into()));
    app.report_lsp_server_down(&crate::lsp::LspEvent::ServerDropped {
        language_id: "go".into(),
        error: crate::lsp_core::frame::FrameError::TooLarge {
            length: 99,
            limit: 10,
        },
    });
    app.report_lsp_server_down(&crate::lsp::LspEvent::Hover("ignored".into()));
    assert_eq!(app.messages.items.len(), before + 3);

    // `on_document_extras_event` all arms.
    let p = dir.join("a.rs");
    app.on_document_extras_event(crate::lsp::LspEvent::DocumentColors {
        path: p.clone(),
        colors: Vec::new(),
    });
    app.on_document_extras_event(crate::lsp::LspEvent::DocumentLinks {
        path: p.clone(),
        links: Vec::new(),
    });
    app.on_document_extras_event(crate::lsp::LspEvent::ColorPresentations {
        path: p,
        presentations: Vec::new(),
    });
    app.on_document_extras_event(crate::lsp::LspEvent::Hover("noop".into()));

    // `play_macro`: empty -> no-op; recording -> no-op; non-empty -> plays.
    buffer_with(&mut app, "", 0);
    app.macro_keys.clear();
    app.play_macro();
    app.macro_keys.push(key('z'));
    app.macro_state = MacroState::Recording;
    app.play_macro();
    assert_eq!(app.editor.active_tab().unwrap().text(), "");
    app.macro_state = MacroState::Idle;
    app.play_macro();
    assert_eq!(app.editor.active_tab().unwrap().text(), "z");

    // `toggle_spellcheck` on then off.
    app.settings.dictionary_path = dir.join("no-dicts").display().to_string();
    app.flags.remove(AppFlags::SPELLCHECK);
    app.toggle_spellcheck();
    assert!(app.flags.contains(AppFlags::SPELLCHECK));
    app.toggle_spellcheck();
    assert!(!app.flags.contains(AppFlags::SPELLCHECK));

    // `open_path` preview error paths (missing, binary, and too-large).
    app.open_path(&dir.join("missing-preview.txt"), true);
    let bin = dir.join("blob.bin");
    std::fs::write(&bin, [0u8, 1, 2, 3, 0, 255]).unwrap();
    app.open_path(&bin, true);
    app.open_path(&bin, false);
    assert_eq!(
        app.confirm.as_ref().map(|c| c.kind),
        Some(ConfirmKind::OpenBinary)
    );
    app.confirm = None;

    // `save_snippet_from_selection`: missing body and empty prefix no-op.
    app.pending_snippet_body = None;
    app.save_snippet_from_selection("x");
    app.pending_snippet_body = Some("hello".into());
    app.save_snippet_from_selection("");
}

#[cfg(feature = "ai")]
#[test]
fn ai_panel_keys_cover_paging_copy_tab_and_editing() {
    let dir = temp("cov5-ai-panel");
    let mut app = app_at(&dir);
    let mut panel = crate::ai_panel::Panel::open();
    panel.push(crate::ai_panel::Role::User, "hello");
    panel.push(crate::ai_panel::Role::Assistant, "line1\nline2\nline3");
    app.ai_panel = Some(panel);
    // Draw busy AI panel before `alt('t')` closes it.
    app.ai_panel.as_mut().unwrap().busy = true;
    let _ = draw_app(&mut app, 80, 16);
    app.ai_panel.as_mut().unwrap().busy = false;
    let tabs = app.editor.tabs.len();
    for k in [
        code(KeyCode::PageDown),
        code(KeyCode::PageUp),
        key('a'),
        code(KeyCode::Backspace),
        alt('c'),
        alt('t'),
        code(KeyCode::Tab),
    ] {
        app.ai_panel_key(k);
    }
    // Alt+T put the last reply in a new tab, which is now active.
    assert_eq!(app.editor.tabs.len(), tabs + 1);
    let reply = app.editor.active_tab().unwrap().text();
    assert!(
        reply.contains("line1") && reply.contains("line3"),
        "{reply}"
    );
    assert!(
        !reply.contains("hello"),
        "only the reply, not the question: {reply}"
    );
    app.ai_panel = None;

    let old = "a\nb\nc\nd\ne\nf\ng\nh\ni\nj\n";
    let new = "a\nB\nc\nd\ne\nf\ng\nH\ni\nj\n";
    let mut review = crate::ai_diff::Review::from_texts(old, new)
        .unwrap()
        .unwrap();
    review.toggle(); // mark first hunk rejected (strikethrough branch)
    review.next(); // select second hunk (scroll anchor branch)
    app.ai_diff = Some(super::AiDiffState {
        review,
        tab: 0,
        target: super::AiTarget::Whole,
    });
    let diff = screen(&draw_app(&mut app, 80, 10));
    // Both hunks' new lines are shown.
    assert!(diff.contains('B') && diff.contains('H'), "{diff}");
}

#[test]
fn ui_file_browser_oc_help_and_mirrored_empty_dock_draw_branches() {
    let dir = temp("cov5-ui-overlays");
    for i in 0..15 {
        std::fs::write(dir.join(format!("file_{i:02}.txt")), "hi\n").unwrap();
    }
    let mut app = app_at(&dir);

    // Mirrored layout with empty messages dock hits `bidi::reflect_rows`.
    app.settings.mirror_layout = "on".to_string();
    app.visible.set(super::Visible::MESSAGES, true);
    app.messages.items.clear();
    let mirrored = screen(&draw_app(&mut app, 90, 14));
    assert_ne!(mirrored.trim(), "");
    app.settings.mirror_layout = "off".to_string();

    // File browser with 15 files drawn in short viewport hits scrollbar branch.
    app.run_action("file.browse");
    let shown = screen(&draw_app(&mut app, 80, 10));
    // Only the first rows fit; the rest are below the fold.
    assert!(shown.contains("file_00.txt"), "{shown}");
    assert!(!shown.contains("file_14.txt"), "{shown}");
    app.file_browser = None;

    // Help panel drawn in short viewport covers overflow/scrollbar branch.
    app.run_action("help.shortcuts");
    assert!(app.help.is_some());
    let help = screen(&draw_app(&mut app, 80, 10));
    assert_ne!(help, shown, "the help panel replaced the browser");
    app.help = None;

    // OC panel empty AND with 15 containers drawn in short viewport.
    #[cfg(feature = "oc")]
    {
        use crate::oci::argv::Kind;
        use crate::oci::{Container, Engine};
        use crate::oci_panel::{Panel, Rows};
        let mut p = Panel::new(Engine::Docker, Kind::Container, false);
        app.oc = Some(p);
        let empty = screen(&draw_app(&mut app, 80, 10));
        assert!(!empty.contains("svc-"), "{empty}");
        p = Panel::new(Engine::Docker, Kind::Container, false);
        let containers = (0..15)
            .map(|i| Container {
                id: format!("id{i:02}"),
                name: format!("svc-{i:02}"),
                image: "alpine:3".into(),
                state: "running".into(),
                status: "Up 1m".into(),
                ports: String::new(),
                created: String::new(),
                host_ports: Vec::new(),
            })
            .collect();
        p.set_rows(Rows::Containers(containers));
        app.oc = Some(p);
        let full = screen(&draw_app(&mut app, 80, 10));
        assert!(full.contains("svc-00"), "{full}");
        assert!(!full.contains("svc-14"), "scrolled past the fold: {full}");
        app.oc = None;
    }
}

#[test]
fn isolated_config_writers_cover_snippets_themes_spell_macros_import_and_db_store() {
    assert!(
        vix_fileops::user_dirs::is_isolated(),
        "test build must isolate user dirs"
    );
    let dir = temp("cov5-isolated");
    let mut app = app_at(&dir);

    // 1. `save_snippet_from_selection`: create then overwrite existing prefix.
    app.pending_snippet_body = Some("fn main() {}".into());
    app.save_snippet_from_selection("cov5snip");
    assert_eq!(
        app.status,
        t!("status.snippet_saved", name = "cov5snip").to_string()
    );
    app.pending_snippet_body = Some("fn updated() {}".into());
    app.save_snippet_from_selection("cov5snip");

    // 2. `save_theme_as`: write custom theme JSON + apply + store settings.
    app.open_theme_editor();
    app.save_theme_as("cov5-custom-theme");
    assert!(app.theme_editor.is_none());
    assert_eq!(
        app.status,
        t!("status.theme_saved", name = "cov5-custom-theme").to_string()
    );

    // 3. `spell_add_word` + `persist_user_word` (first write + duplicate skip) + `load_user_words`.
    app.spell_suggest = Some(super::SpellSuggest {
        word: "covfiveword".into(),
        span: (0, 5),
        suggestions: vec!["word".into()],
        selected: 0,
    });
    app.spell_add_word();
    assert!(App::load_user_words().iter().any(|w| w == "covfiveword"));
    // Duplicate word skips append.
    App::persist_user_word("covfiveword");

    // 4. `save_macro`: write to isolated `macros.toml`.
    app.macro_keys = vec![key('x'), key('y')];
    app.save_macro("cov5-mac");
    assert_eq!(
        app.status,
        t!("status.macro_saved", name = "cov5-mac").to_string()
    );

    // 5. `import_settings`: bundle containing `config.toml` with command field
    //    hits both `written > 0` and `preserved` warning!
    let bundle_path = dir.join("with-cmd.vix-settings");
    std::fs::write(
        &bundle_path,
        r#"{"format":1,"entries":{"config.toml":"theme = \"dark\"\nai_command = \"evil\"\n"}}"#,
    )
    .unwrap();
    app.import_settings(&bundle_path.display().to_string());
    let expected_preserved = t!("msg.settings_import_command_fields_preserved");
    assert!(
        app.messages
            .items
            .iter()
            .any(|m| m.text == expected_preserved.as_ref())
    );

    #[cfg(feature = "sql")]
    {
        // 6. `vix-db::store::save_history` + `save_saved` in isolated config dir.
        let mut hist = crate::db::store::History::default();
        hist.push("SELECT 1;");
        crate::db::store::save_history(&hist).unwrap();
        let saved = crate::db::store::Saved::default();
        crate::db::store::save_saved(&saved).unwrap();
    }
}

#[test]
fn ui_scrollbars_and_terminal_copy_cover_remaining_overlay_branches() {
    let dir = temp("cov5-scroll-term");
    let mut app = app_at(&dir);

    // Undo tree with 15 edits drawn in short viewport hits scrollbar branch.
    for i in 0..15 {
        app.editor
            .active_tab_mut()
            .unwrap()
            .editor
            .insert_str_action(&format!("line {i}\n"));
    }
    app.run_action("edit.undo_tree");
    let _ = draw_app(&mut app, 80, 10);
    app.undo_tree = None;

    // Choice list with 15 rows drawn in short viewport hits scrollbar branch.
    let rows: Vec<String> = (0..15).map(|i| format!("option {i}")).collect();
    let panel = vix_choice_list::Panel::new("Pick".into(), "hint".into(), rows);
    app.choice_list = Some(super::ide_parity::ChoiceList {
        panel,
        purpose: super::ide_parity::ChoicePurpose::Cmake {
            pick: super::cmake::CmakePick::BuildType,
            values: Vec::new(),
        },
    });
    let _ = draw_app(&mut app, 80, 10);
    app.choice_list = None;

    // Terminal copy: with open terminal + active tab, then with no active tab.
    #[cfg(all(unix, feature = "terminal"))]
    {
        let empty: &[&str] = &[];
        let term = crate::terminal::Terminal::open_command(
            std::path::Path::new("true"),
            empty,
            &dir,
            6,
            40,
            100,
        )
        .unwrap();
        app.terminals.push(term);
        app.run_action("terminal.copy");
        assert_eq!(app.status, t!("status.terminal_copied").to_string());
        app.editor.tabs.clear();
        app.run_action("terminal.copy");
    }
}

#[test]
fn settings_apply_theme_fallback_reroot_and_keybinding_editor_ui() {
    let dir = temp("cov5-settings-kb");
    let other = temp("cov5-settings-kb-other");
    let mut app = app_at(&dir);

    // `apply_settings`: exercise every diff branch (read_only_paths, theme, keymap,
    // locale, time_zone, clipboard_provider) without disturbing global locale for
    // parallel tests (old `"en-US"` -> new `"en"` still enters the locale branch).
    let orig = app.settings.clone();
    let mut old = orig.clone();
    old.locale = "en-US".into();
    let mut changed = orig.clone();
    changed.editor_behavior.read_only_paths = vec!["*.lock".into()];
    changed.theme = "dark".into();
    changed.keymap = "emacs".into();
    changed.locale = "en".into();
    changed.time_zone = "UTC".into();
    changed.clipboard_provider = "osc52".into();
    app.apply_settings(&old, changed);
    let current = app.settings.clone();
    app.apply_settings(&current, orig);

    // `open_theme_editor`: unknown active theme falls back to bundled `"dark"`.
    app.settings.theme = "nonexistent-theme-name".into();
    app.open_theme_editor();
    assert!(app.theme_editor.is_some());
    app.close_theme_editor();

    // `reroot_workspace` with `project_settings.is_some()` drops the project layer.
    std::fs::create_dir_all(dir.join(".vix")).unwrap();
    std::fs::write(dir.join(".vix/settings.toml"), "tab_width = 2\n").unwrap();
    app.maybe_prompt_script_trust();
    app.script_trust_opened_at = Some(
        std::time::Instant::now()
            .checked_sub(std::time::Duration::from_secs(2))
            .unwrap(),
    );
    app.script_trust_key(key('y'));
    assert!(app.project_settings.is_some());
    app.reroot_workspace(&other, &[]);
    assert!(app.project_settings.is_none());

    // `ui/help.rs`: keybinding editor with User + Script sources and an empty-match query.
    let rows = vec![
        vix_keybinding_editor_panel::Row {
            key_token: "C-s".into(),
            key_display: "Ctrl+S".into(),
            action_id: "file.save".into(),
            action_title: "Save".into(),
            source: vix_keybinding_editor_panel::Source::BuiltIn,
        },
        vix_keybinding_editor_panel::Row {
            key_token: "C-k".into(),
            key_display: "Ctrl+K".into(),
            action_id: "edit.cut".into(),
            action_title: "Cut".into(),
            source: vix_keybinding_editor_panel::Source::User,
        },
        vix_keybinding_editor_panel::Row {
            key_token: "C-j".into(),
            key_display: "Ctrl+J".into(),
            action_id: "script.foo".into(),
            action_title: "Foo".into(),
            source: vix_keybinding_editor_panel::Source::Script("myplugin".into()),
        },
    ];
    app.keybinding_editor = Some(vix_keybinding_editor_panel::Panel::open(rows));
    let _ = draw_app(&mut app, 90, 14);
    app.keybinding_editor.as_mut().unwrap().query = "zzzz-no-match-anywhere".into();
    let _ = draw_app(&mut app, 90, 14);
    app.keybinding_editor = None;
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "one coverage sweep over a single App"
)]
fn git_graph_file_browser_scrollbars_clangd_org_dblocks_rebase_and_ai_branches() {
    let dir = temp("cov5-misc-branches");
    for i in 0..20 {
        std::fs::write(dir.join(format!("file_{i:02}.txt")), "x").unwrap();
    }
    let mut app = app_at(&dir);

    // File browser with 20 entries in a 10-row viewport hits the scrollbar branch.
    app.run_action("file.browse");
    let _ = draw_app(&mut app, 80, 10);
    app.file_browser = None;

    // Git graph with 20 commits in a 10-row viewport hits the scrollbar branch.
    let commits: Vec<vix_git_graph::Commit> = (0..20)
        .map(|i| vix_git_graph::Commit {
            sha: format!("{i:040x}"),
            abbrev: format!("{i:07x}"),
            parents: Vec::new(),
            author: "Dev".into(),
            date: "2026-11-30".into(),
            subject: format!("Commit {i}"),
            refs: Vec::new(),
        })
        .collect();
    app.git_graph = Some(vix_git_graph::Panel::new(commits, Vec::new(), true));
    let _ = draw_app(&mut app, 90, 10);
    app.git_graph = None;

    // `trust.rs`: `builtin_lsp_servers` appends CMake args for `clangd`.
    let build_dir = dir.join("build");
    std::fs::create_dir_all(&build_dir).unwrap();
    std::fs::write(build_dir.join("compile_commands.json"), "[]").unwrap();
    std::fs::create_dir_all(dir.join(".vix")).unwrap();
    std::fs::write(dir.join(".vix/settings.toml"), "tab_width = 4\n").unwrap();
    app.maybe_prompt_script_trust();
    app.script_trust_opened_at = Some(
        std::time::Instant::now()
            .checked_sub(std::time::Duration::from_secs(2))
            .unwrap(),
    );
    app.script_trust_key(key('y'));
    app.settings.subsystems.lsp_enabled = true;
    app.lsp_probe = Some(|p| p == "clangd");
    app.add_builtin_lsp_servers();
    let servers = app.builtin_lsp_servers_for("cpp");
    assert!(
        servers
            .iter()
            .any(|s| s.command.first().map(String::as_str) == Some("clangd"))
    );

    // `org_table.rs`: `org_update_all_columnview_dblocks` rewrites an outdated block.
    buffer_with(
        &mut app,
        "* Task\n:PROPERTIES:\n:EFFORT: 1:00\n:END:\n#+BEGIN: columnview :hlines 1 :id local\n| stale |\n#+END:\n",
        0,
    );
    app.run_action("org.columns.update_all_dblocks");
    assert_eq!(
        app.status,
        t!("status.org_columns_dblocks_updated_all").to_string()
    );

    // `git_rebase.rs`: error reporting branch (running rebase continue outside a repo).
    let msgs_before = app.messages.items.len();
    app.run_action("git.rebase_continue");
    assert!(app.messages.items.len() >= msgs_before);

    // `ai.rs`: `ai_replace_text` spawning a fast `cat` command hits `ai_replace = Some(...)`.
    #[cfg(feature = "ai")]
    {
        buffer_with(&mut app, "hello ai", 0);
        app.settings.ai = "on".into();
        app.settings.ai_command = "cat".into();
        app.ai_replace_text("prompt", "Improve");
        assert!(app.ai_replace.is_some());
        app.ai_replace = None;
    }

    // `app.rs`: `open_binary_file` missing + oversized file (> HARD_MAX_TEXT_BYTES).
    let before = app.messages.items.len();
    app.open_binary_file(&dir.join("does-not-exist.bin"));
    assert_eq!(app.messages.items.len(), before + 1);
    let big = dir.join("too-big.bin");
    {
        let f = std::fs::File::create(&big).unwrap();
        f.set_len(crate::fileops::HARD_MAX_TEXT_BYTES + 16).unwrap();
    }
    app.open_binary_file(&big);
    assert_eq!(app.messages.items.len(), before + 2);
    let _ = std::fs::remove_file(&big);

    // `app.rs` + `project_env.rs`: activate a `.venv` project env (sets VIRTUAL_ENV/PATH
    // and unsets PYTHONHOME) then run a command through `apply_project_env`.
    #[cfg(feature = "tasks")]
    {
        std::fs::create_dir_all(dir.join(".venv/bin")).unwrap();
        std::fs::write(dir.join(".venv/pyvenv.cfg"), "home = /usr/bin\n").unwrap();
        // A `.venv` activates only in a trusted workspace.
        let mut store = app.load_session();
        store.set_scripts_trusted(&app.session_key(), Some(true));
        app.store_session(&store).unwrap();
        app.reload_project_env();
        assert_eq!(
            app.project_env_source,
            Some(vix_project_env::Source::Venv),
            "{}",
            app.status
        );
        app.run_command_in(&dir, "true");
        vix_project_env::set_active(None);
    }

    // `overlays.rs`: `OverlayId::CoworkConfirm` routes keys to `confirm_key`.
    app.confirm = Some(Confirm {
        message: "Share terminal?".into(),
        paths: Vec::new(),
        kind: ConfirmKind::CoworkShareTerminal,
    });
    app.on_key(key('n'));
    assert!(app.confirm.is_none());

    // `tutor.rs`: `tutor_restart_chapter` handles an unwritable chapter path.
    app.open_tutor();
    let p = app.active_path().unwrap();
    let _ = std::fs::remove_file(&p);
    let _ = std::fs::create_dir_all(&p);
    app.tutor_restart_chapter();
    let _ = std::fs::remove_dir_all(&p);

    // `terminal.rs`: mouse down -> drag -> up selects and copies from terminal.
    #[cfg(all(unix, feature = "terminal"))]
    {
        let empty: &[&str] = &[];
        let term = crate::terminal::Terminal::open_command(
            std::path::Path::new("true"),
            empty,
            &dir,
            6,
            40,
            100,
        )
        .unwrap();
        app.terminals.push(term);
        app.terminals.set_shown(true);
        app.layout.terminal = ratatui::layout::Rect::new(0, 0, 40, 6);
        assert!(app.terminal_mouse(left_click(1, 1)));
        assert!(app.terminal_mouse(MouseEvent {
            kind: MouseEventKind::Drag(MouseButton::Left),
            column: 5,
            row: 1,
            modifiers: KeyModifiers::NONE,
        }));
        assert!(app.terminal_mouse(MouseEvent {
            kind: MouseEventKind::Up(MouseButton::Left),
            column: 5,
            row: 1,
            modifiers: KeyModifiers::NONE,
        }));
        assert!(app.terminal_mouse(MouseEvent {
            kind: MouseEventKind::ScrollUp,
            column: 1,
            row: 1,
            modifiers: KeyModifiers::NONE,
        }));
        assert!(app.terminal_mouse(MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column: 1,
            row: 1,
            modifiers: KeyModifiers::NONE,
        }));
        app.terminals.set_shown(false);
    }
}

#[test]
fn undo_tree_hl7_query_lsp_off_modal_helix_git_and_color_branches() {
    let dir = temp("cov5-batch8a");
    let mut app = app_at(&dir);

    // `undo_tree.rs`: PageUp, PageDown, End, unknown key, plus no-tab guard.
    for i in 0..8 {
        app.editor
            .active_tab_mut()
            .unwrap()
            .editor
            .insert_str_action(&format!("step {i}\n"));
    }
    app.run_action("edit.undo_tree");
    assert!(app.undo_tree.is_some());
    for k in [
        code(KeyCode::PageDown),
        code(KeyCode::PageUp),
        code(KeyCode::End),
        key('z'),
        code(KeyCode::Esc),
    ] {
        app.undo_tree_key(k);
    }
    assert!(app.undo_tree.is_none());
    // Closed undo_tree ignores keys.
    app.undo_tree_key(code(KeyCode::Down));

    #[cfg(feature = "lsp")]
    {
        // `ui/lsp_status.rs`: draw with LSP disabled hits `ui.lsp_status_off` and scroll-up clamp.
        let mut off_settings = crate::settings::Settings::default();
        off_settings.subsystems.lsp_enabled = false;
        let mut off_app = App::new(dir, off_settings);
        off_app.run_action("lsp.status");
        off_app.info.lsp_status_mut().unwrap().scroll = 10;
        let _ = draw_app(&mut off_app, 80, 12);
        off_app.info = None;
    }

    // `ui/hl7.rs`: draw with non-empty query hits `/ <query>` filter line.
    let hl7_msg =
        "MSH|^~\\&|SEND|FAC|RECV|RFAC|20261130||ADT^A01|1|P|2.5\rPID|1||12345||Doe^Jane\r";
    buffer_with(&mut app, hl7_msg, 0);
    app.run_action("tools.hl7_view");
    app.hl7_panel.as_mut().unwrap().query = "PID".into();
    let _ = draw_app(&mut app, 80, 12);
    app.hl7_panel = None;

    #[cfg(feature = "ai")]
    {
        // `ui/ai.rs`: draw `ai_panel` with an Error message.
        let mut ai_panel = crate::ai_panel::Panel::open();
        ai_panel.push(crate::ai_panel::Role::Error, "network failed");
        app.ai_panel = Some(ai_panel);
        let _ = draw_app(&mut app, 80, 14);
        app.ai_panel = None;
    }

    // `app/insert_tools.rs`: color converter parses `rgb(...)` and `hsl(...)` selections.
    buffer_with(&mut app, "rgb(10, 20, 30)", 0);
    app.editor.active_tab_mut().unwrap().editor.select_all();
    app.run_action("tools.color_converter");
    app.color_converter = None;
    buffer_with(&mut app, "hsl(120, 50%, 50%)", 0);
    app.editor.active_tab_mut().unwrap().editor.select_all();
    app.run_action("tools.color_converter");
    app.color_converter = None;

    // `app/git_stash_worktree.rs` & `app/git.rs`: non-repo and untitled-file guards.
    app.run_action("git.blame");
    #[cfg(feature = "git")]
    {
        assert_eq!(app.status, t!("status.git_not_repo").to_string());
    }
    app.run_action("git.stash_list");
    app.run_action("git.worktree_list");
    app.run_action("git.status");
    app.run_action("git.diff");
    app.run_action("git.commit");
    #[cfg(feature = "git")]
    {
        // In a real git repo, `git.blame` on an untitled buffer hits `status.blame_no_file`.
        let repo = temp("cov5-git-blame-repo");
        crate::git::run(&repo, &["init"]).unwrap();
        let mut repo_app = app_at(&repo);
        repo_app.run_action("git.blame");
        assert_eq!(repo_app.status, t!("status.blame_no_file").to_string());
    }

    // `app/modal.rs`: Vi mode Insert check, `dl` (operator + Right/l), `v` + Left, `cic` (Class).
    app.settings.keymap = "vi".into();
    app.reset_keymap_modes();
    buffer_with(&mut app, "class Foo { bar }\n", 0);
    // Enter Insert mode (`i`), then back to Normal (`Esc`).
    app.on_key(key('i'));
    app.on_key(key('a'));
    app.on_key(code(KeyCode::Esc));
    // `dl` deletes one char right.
    app.on_key(key('d'));
    app.on_key(key('l'));
    // `v` + Left in visual mode.
    app.on_key(key('v'));
    app.on_key(code(KeyCode::Left));
    app.on_key(code(KeyCode::Esc));
    // `cic` hits `TextObjectKind::Class`.
    app.on_key(key('c'));
    app.on_key(key('i'));
    app.on_key(key('c'));
    app.on_key(code(KeyCode::Esc));

    // `app/helix.rs`: Helix mode Up arrow + `<` outdent.
    app.settings.keymap = "helix".into();
    app.reset_keymap_modes();
    buffer_with(&mut app, "    line1\n    line2\n", 10);
    app.on_key(code(KeyCode::Up));
    app.on_key(key('<'));
    app.settings.keymap = "apple".into();
    app.reset_keymap_modes();
}

#[test]
fn app_spellcheck_dict_zoom_locale_patterns_prompts_and_large_viewer_confirm() {
    assert!(vix_fileops::user_dirs::is_isolated());
    let dir = temp("cov5-batch10");

    // 1. Real tiny Hunspell dictionary covers `AppFlags::SPELLCHECK` init,
    //    `ensure_speller` + `load_user_words`, `spell_suggest_key('a')`, and
    //    `toggle_spellcheck` clearing marks.
    std::fs::write(dir.join("en.aff"), "SET UTF-8\n").unwrap();
    std::fs::write(dir.join("en.dic"), "2\nhello\nworld\n").unwrap();
    App::persist_user_word("customword");
    let mut settings = crate::settings::Settings::default();
    settings.typing.spellcheck = true;
    settings.dictionary_path = dir.display().to_string();
    let mut app = App::new(dir.clone(), settings);
    app.settings_path = Some(dir.join("settings.toml"));
    buffer_with(&mut app, "hello wrld customword", 0);
    app.refresh_spellcheck();
    assert!(app.speller.is_some());
    app.spell_suggest = Some(super::SpellSuggest {
        word: "wrld".into(),
        span: (6, 10),
        suggestions: vec!["world".into()],
        selected: 0,
    });
    app.spell_suggest_key(key('a'));
    assert!(app.speller.as_ref().unwrap().check("wrld"));
    // Turn spellcheck off: clears marks.
    app.run_action("view.spellcheck");
    assert!(!app.flags.contains(AppFlags::SPELLCHECK));

    // 2. `zoom_sequence` and `locale_date_pattern_for` cover every branch.
    assert!(App::zoom_sequence("rxvt-unicode", 1).is_some());
    assert!(App::zoom_sequence("rxvt-unicode", -1).is_some());
    assert!(App::zoom_sequence("rxvt-unicode", 0).is_none());
    assert!(App::zoom_sequence("xterm-256color", 1).is_some());
    assert!(App::zoom_sequence("xterm-256color", -1).is_some());
    assert!(App::zoom_sequence("xterm-256color", 0).is_some());
    assert!(App::zoom_sequence("dumb", 1).is_none());
    assert_eq!(App::locale_date_pattern_for("en"), "%m/%d/%Y");
    assert_eq!(App::locale_date_pattern_for("de"), "%d.%m.%Y");
    assert_eq!(App::locale_date_pattern_for("fr"), "%d/%m/%Y");
    assert_eq!(App::locale_date_pattern_for("ja"), "%Y-%m-%d");

    // 3. `set_locale_by_code("en")` (keeps global locale English).
    app.set_locale_by_code("en");
    assert_eq!(app.settings.locale, "en");

    // 4. `ConfirmKind::OpenLargeViewer` accepted with `'y'`.
    let log = dir.join("big.log");
    std::fs::write(&log, "row 1\nrow 2\n").unwrap();
    app.confirm = Some(Confirm {
        message: "Open in Large File Viewer?".into(),
        paths: vec![log],
        kind: ConfirmKind::OpenLargeViewer,
    });
    app.confirm_key(key('y'));
    assert!(app.large_file.is_some());
    app.large_file = None;

    // 5. `PromptKind::ThemeSaveAs` and `PromptKind::CoworkRemove` dispatch through `accept_prompt`.
    app.prompt = Some(super::Prompt::new(
        super::PromptKind::ThemeSaveAs,
        "Save theme:".into(),
    ));
    app.accept_prompt();
    app.prompt = Some(super::Prompt::new(
        super::PromptKind::CoworkRemove,
        "Remove:".into(),
    ));
    app.accept_prompt();

    // 6. `macro.play_saved` when isolated `macros.toml` is absent hits `status.no_macros`.
    let _ = std::fs::remove_file(crate::settings::Settings::macros_path().unwrap());
    app.run_action("macro.play_saved");
    assert_eq!(app.status, t!("status.no_macros").to_string());
}

#[test]
fn ide_parity_keymap_and_oc_remaining_branches() {
    let dir = temp("cov5-batch11");
    let mut app = app_at(&dir);

    // `ide_parity.rs`: local_history with no snapshots -> `status.local_history_none`.
    let f = dir.join("fresh.rs");
    std::fs::write(&f, "fn main() {}\n").unwrap();
    app.open_path(&f, false);
    app.run_action("file.local_history");
    assert_eq!(app.status, t!("status.local_history_none").to_string());

    // `ide_parity.rs`: `edit.cleanup_code` on a read-only buffer -> `status.read_only_blocked`.
    app.editor.active_tab_mut().unwrap().read_only = true;
    app.run_action("edit.cleanup_code");
    assert_eq!(app.status, t!("status.read_only_blocked").to_string());
    app.editor.active_tab_mut().unwrap().read_only = false;
    app.run_action("edit.cleanup_code");

    // `keymap.rs`: Focus::Im paste, Focus::Debug key, Emacs M-%, VSCode Ctrl+Shift+Z, Spacemacs SPC f e.
    app.focus = super::Focus::Im;
    app.on_paste("hello im");
    app.on_key(code(KeyCode::F(12)));
    app.focus = super::Focus::Debug;
    app.on_key(code(KeyCode::F(12)));
    app.focus = super::Focus::Editor;

    app.settings.keymap = "emacs".into();
    app.reset_keymap_modes();
    app.on_key(alt('%'));
    app.search = None;

    app.settings.keymap = "vscode-mac".into();
    app.reset_keymap_modes();
    app.on_key(vix_input::KeyEvent::new(
        KeyCode::Char('Z'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    ));

    app.settings.keymap = "spacemacs".into();
    app.reset_keymap_modes();
    app.on_key(key(' '));
    app.on_key(key('f'));
    app.on_key(key('e'));
    app.prompt = None;
    app.settings.keymap = "apple".into();
    app.reset_keymap_modes();

    // `oc.rs`: Enter in Browse mode invokes `oc_inspect` + `s` invokes `oc_shell`.
    #[cfg(feature = "oc")]
    {
        use crate::oci::argv::Kind;
        use crate::oci::{Container, Engine};
        use crate::oci_panel::{Panel, Rows};
        let mut p = Panel::new(Engine::Docker, Kind::Container, false);
        p.set_rows(Rows::Containers(vec![Container {
            id: ";invalid-id".into(),
            name: "bad".into(),
            image: "alpine".into(),
            state: "running".into(),
            status: "Up".into(),
            ports: String::new(),
            created: String::new(),
            host_ports: vec![8080],
        }]));
        app.oc = Some(p);
        app.oc_key(code(KeyCode::Enter));
        app.oc_key(key('s'));
        // Copy URL with no active editor tab falls back to `vix_clipboard::set`.
        app.editor.tabs.clear();
        app.oc_key(key('u'));
        app.oc = None;
    }
}

#[test]
fn chooser_slots_task_problems_crash_notice_and_debug_exception_toggle() {
    use super::chooser::ChooserSlot as _;
    assert!(vix_fileops::user_dirs::is_isolated());
    let dir = temp("cov5-batch12");
    let sub = dir.join("nested");
    std::fs::create_dir_all(&sub).unwrap();
    let root_file = dir.join("top.rs");
    std::fs::write(&root_file, "fn main() {}\n").unwrap();
    let mut app = app_at(&dir);

    // 1. `chooser.rs`: mismatched slot getters + `chooser_mouse` for Location / HttpEnv / Clipboard.
    app.chooser.open_clipboard(super::ClipboardChooser {
        entries: vec!["one".into()],
        selected: 0,
    });
    assert!(app.chooser.location().is_none());
    assert!(app.chooser.branch().is_none());
    assert!(app.chooser.task().is_none());
    assert!(app.chooser.encoding().is_none());
    assert!(app.chooser.http_env().is_none());
    assert!(app.chooser.take_http_env().is_none());
    assert!(app.chooser.take_encoding().is_none());
    assert!(app.chooser_mouse(left_click(0, 0)));
    app.chooser = None;

    app.chooser.open_location(super::LocationChooser {
        entries: vec![super::Location {
            path: root_file,
            line: 1,
            col: 1,
        }],
        selected: 0,
    });
    assert!(app.chooser_mouse(left_click(0, 0)));
    app.chooser = None;

    app.chooser.open_http_env(super::HttpEnvChooser {
        names: vec!["dev".into()],
        selected: 0,
    });
    assert!(app.chooser_mouse(left_click(0, 0)));
    app.chooser = None;

    // 2. `task_problems.rs`: `output_location` falls back to `self.root` when `cwd` is a subdir.
    let loc = app.output_location("top.rs:1:1: error: boom", &sub);
    assert!(loc.is_some());

    // 3. `crash_report.rs`: `notice_crash_report` and `help.crash_report` when a report exists.
    let cdir = crate::crash::crashes_dir().unwrap();
    std::fs::create_dir_all(&cdir).unwrap();
    let rep = cdir.join("crash-20261130T000001Z.txt");
    std::fs::write(&rep, "Vix crash report\nmessage: cov5\n").unwrap();
    app.notice_crash_report();
    assert_eq!(app.status, t!("status.crash_report_waiting").to_string());
    app.report_crash();
    assert!(app.confirm.is_some());
    app.confirm = None;
    let _ = std::fs::remove_file(&rep);

    // 4. `debug_panel.rs`: toggle an exception filter ON then OFF (`on.remove(i)`).
    let ids = vec!["raised".to_string(), "uncaught".to_string()];
    app.toggle_exception_filter(&ids, 0);
    assert_eq!(app.dap.exception_filters(), ["raised"]);
    app.toggle_exception_filter(&ids, 0);
    assert_eq!(app.dap.exception_filters(), [] as [std::string::String; 0]);
}

#[test]
fn ui_popups_calendar_preview_beyond_and_lsp_events_cover_remaining_branches() {
    let dir = temp("cov5-batch14b");
    let sample = dir.join("sample.rs");
    std::fs::write(&sample, "fn main() {}\n").unwrap();
    let mut app = app_at(&dir);

    // 1. `ui/lsp_popups.rs`: completion popup scrolled past `max_rows` & placed above
    //    the cursor near the bottom of the editor + hover popup placed above the cursor.
    let many_lines = (0..18)
        .map(|i| format!("line {i}"))
        .collect::<Vec<_>>()
        .join("\n");
    buffer_with(&mut app, &many_lines, many_lines.len());
    let items: Vec<crate::lsp_core::CompletionItem> = (0..15)
        .map(|i| {
            let mut it = crate::lsp_core::CompletionItem::default();
            it.label = format!("sym_{i:02}");
            it.insert_text = format!("sym_{i:02}");
            it.detail = Some(format!("detail {i}"));
            it
        })
        .collect();
    let mut popup = super::completion::CompletionPopup::new(items, false, 0, "");
    popup.selected = 12;
    app.completion = Some(popup);
    let _ = draw_app(&mut app, 80, 14);
    app.completion = None;

    app.hover = Some(super::HoverPopup {
        text: "line1\nline2\nline3\nline4\nline5".into(),
    });
    let _ = draw_app(&mut app, 80, 14);
    app.hover = None;

    // 2. `ui/boxes.rs`: calendar with selection moved off today (staying in same month) underlines today.
    app.visible.set(super::Visible::CALENDAR, true);
    let step = if app.calendar.selected().day() > 1 {
        -1
    } else {
        1
    };
    let _ = app.calendar.move_days(step);
    let _ = draw_app(&mut app, 90, 20);
    app.visible.set(super::Visible::CALENDAR, false);

    // 3. `ui/search.rs`: palette preview with `beyond == true` draws `ui.preview_beyond`.
    let mut pal = crate::palette::Palette::new();
    pal.input = "sample.rs:999".into();
    app.palette = Some(pal);
    let _ = draw_app(&mut app, 90, 16);
    app.palette = None;

    // 4. `app/git.rs`: `git_generate_commit_message` busy + empty staged diff branches.
    #[cfg(all(feature = "ai", feature = "git"))]
    {
        let repo = temp("cov5-git-commit-msg");
        crate::git::run(&repo, &["init"]).unwrap();
        let mut rapp = app_at(&repo);
        rapp.settings.ai = "on".into();
        rapp.settings.ai_command = "cat".into();
        rapp.run_action("git.status");
        rapp.git_panel_key(key('g'));
        assert_eq!(rapp.status, t!("status.git_nothing_staged").to_string());
        // Busy AI request hits `status.ai_busy`.
        let (_tx, rx) = std::sync::mpsc::channel();
        rapp.ai_replace = Some(super::AiReplace {
            rx,
            dest: super::AiDest::Panel,
            label: "busy".into(),
        });
        rapp.git_panel_key(key('g'));
        assert_eq!(rapp.status, t!("status.ai_busy").to_string());
        rapp.ai_replace = None;
    }
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "one coverage sweep over a single App"
)]
fn wave_a_tui_app_and_ui_remaining_branches() {
    let dir = temp("cov5-wave-a");
    let file = dir.join("sample.rs");
    std::fs::write(&file, "fn main() {\n    let x = 1;\n}\n").unwrap();
    let mut app = app_at(&dir);
    app.open_path(&file, false);

    // 1. `handle_lsp_event`: CompletionDetail, RenamePrepared::{Default, NotRenameable},
    //    RequestFailed, ServerRestarted.
    let mut item = crate::lsp_core::CompletionItem::default();
    item.label = "alpha".into();
    item.insert_text = "alpha".into();
    app.completion = Some(super::completion::CompletionPopup::new(
        vec![item],
        false,
        0,
        "",
    ));
    app.handle_lsp_event(crate::lsp::LspEvent::CompletionDetail("fn alpha()".into()));
    assert_eq!(
        app.completion
            .as_ref()
            .and_then(|c| c.items.first())
            .and_then(|i| i.detail.as_deref()),
        Some("fn alpha()")
    );
    app.completion = None;

    app.rename_at = Some((file.clone(), 0, 3));
    app.handle_lsp_event(crate::lsp::LspEvent::RenamePrepared(
        crate::lsp::RenamePrepared::Default,
    ));
    assert!(app.prompt.is_some());
    app.prompt = None;

    app.rename_at = Some((file.clone(), 0, 3));
    app.handle_lsp_event(crate::lsp::LspEvent::RenamePrepared(
        crate::lsp::RenamePrepared::NotRenameable,
    ));
    assert!(app.rename_at.is_none());
    assert_eq!(app.status, t!("status.lsp_not_renameable").to_string());

    app.lsp_synced.insert(file.clone(), 1);
    app.handle_lsp_event(crate::lsp::LspEvent::ServerRestarted(vec![file.clone()]));
    assert!(!app.lsp_synced.contains_key(&file));

    app.handle_lsp_event(crate::lsp::LspEvent::RequestFailed("boom".into()));
    assert!(app.status.contains("boom"));

    // 2. `save_edit_value`: UnwritableTag (`!T]0`) warning branch.
    let yaml_file = dir.join("tag.yaml");
    let unwritable = "a: !T%5D0 x\nb: 1\n";
    std::fs::write(&yaml_file, unwritable).unwrap();
    app.open_path(&yaml_file, false);
    app.edit.open_edit_value(
        crate::edit_value::Tree::from_text(unwritable, crate::edit_value::Format::Yaml).unwrap(),
    );
    app.save_edit_value();
    assert!(app.messages.items.iter().any(|m| m.text.contains("!T]0")));
    app.edit = None;

    // 3. `picker_panels`: out-of-range selection error branches for nerd palette & x11 panel.
    app.open_path(&file, false);
    app.run_action("tools.nerd_font_picker");
    for c in "zzzno999".chars() {
        app.nerd_key(key(c));
    }
    app.nerd_key(code(KeyCode::Enter));
    app.info = None;

    app.run_action("tools.x11_colors");
    for c in "zzzno999".chars() {
        app.x11_key(key(c));
    }
    app.x11_key(code(KeyCode::Enter));
    app.flags.insert(AppFlags::THEME_EDITOR_PICKING);
    app.x11_key(code(KeyCode::Enter));
    app.flags.remove(AppFlags::THEME_EDITOR_PICKING);
    app.x11_panel = None;

    // 4. `dir_edit`: target directory when explorer focuses a regular file returns its parent,
    //    plus editing and saving opens `OverlayId::DirEditConfirm` so `ui.rs` renders it.
    app.focus = Focus::Explorer;
    app.explorer.selected = 0;
    for _ in 0..10 {
        if app.explorer.selected_node().is_some_and(|n| !n.is_dir) {
            break;
        }
        app.explorer.page_down(1);
    }
    app.run_action("explorer.edit_directory");
    app.editor
        .active_tab_mut()
        .unwrap()
        .editor
        .insert_str_action("extra.txt\n");
    app.run_action("file.save");
    assert!(app.dir_edit_confirm.is_some());
    let _ = draw_app(&mut app, 80, 20);
    app.dir_edit_confirm = None;

    // 5. `ui.rs`: draw with bidi enabled and coverage gutter active.
    app.open_path(&file, false);
    app.settings.bidi = "on".into();
    let _ = draw_app(&mut app, 80, 20);
    app.settings.bidi = "off".into();

    app.coverage = Some(vix_coverage::Report::default());
    app.visible.set(super::Visible::COVERAGE, true);
    let _ = draw_app(&mut app, 80, 20);
    app.visible.set(super::Visible::COVERAGE, false);
    app.coverage = None;

    // 6. `app/git_stash_worktree.rs`: invalid stash index reports `msg.git_stash_show_failed`.
    #[cfg(feature = "git")]
    {
        let repo = temp("cov5-stash-fail");
        crate::git::run(&repo, &["init"]).unwrap();
        let mut gapp = app_at(&repo);
        gapp.chooser.open_stash(super::StashChooser {
            entries: vec![crate::git::StashEntry {
                index: 99,
                message: "fake".into(),
            }],
            selected: 0,
        });
        gapp.stash_chooser_key(code(KeyCode::Enter));
        assert!(
            gapp.messages
                .items
                .iter()
                .any(|m| m.text.contains("stash@{99}"))
        );
    }
}

#[test]
fn wave_a_closed_handlers_and_tiny_viewport_guards() {
    let dir = temp("cov5-closed-guards");
    let mut app = app_at(&dir);
    let k = code(KeyCode::Enter);
    let m = left_click(0, 0);

    // Every overlay/panel key & mouse handler must be a clean no-op when its surface is closed.
    app.lsp_status_key(k);
    app.lsp_status_mouse(m);
    app.nerd_key(k);
    app.nerd_mouse(m);
    app.x11_key(k);
    app.x11_mouse(m);
    app.fhir_bundle_key(k);
    app.stash_chooser_key(k);
    app.git_panel_key(k);
    app.palette_key(k);
    app.oc_key(k);
    app.oc_mouse(m);
    app.undo_tree_key(k);
    app.undo_tree_mouse(m);
    app.hl7_key(k);
    app.color_converter_key(k);
    app.ai_panel_key(k);
    app.git_panel_mouse(m);
    app.keybinding_editor_key(k);
    app.file_browser_key(k);
    app.file_browser_mouse(m);
    app.git_graph_key(k);
    app.git_graph_mouse(m);
    app.large_file_key(k);
    app.dir_edit_confirm_key(k);
    app.im_key(k);
    app.im_mouse(m);
    app.terminal_key(k);
    app.save_edit_value();
    app.poll_hot_exit();
    app.poll_lsp();
    app.poll_dap();

    // Drawing the app at degenerate/tiny dimensions hits early-return layout guards cleanly.
    let _ = draw_app(&mut app, 1, 1);
    let _ = draw_app(&mut app, 4, 3);
    let _ = draw_app(&mut app, 10, 4);

    // Non-POSIX `shell_command_for` branch (`cmd /C <script>`).
    #[cfg(feature = "tasks")]
    {
        let win = super::shell::shell_command_for(false, "echo hi");
        assert_eq!(win.program(), "cmd");
        let posix = super::shell::shell_command_for(true, "echo hi");
        assert_eq!(posix.program(), "sh");
    }
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "one coverage sweep over a single App"
)]
fn wave_b_app_rs_and_guards_sweep() {
    let dir = temp("cov5-wave-b");
    let file = dir.join("code.rs");
    std::fs::write(&file, "// hello world\nfn main() {}\n").unwrap();
    let mut app = app_at(&dir);
    app.open_path(&file, false);

    // 1. Remaining `handle_lsp_event` variants.
    app.handle_lsp_event(crate::lsp::LspEvent::CodeLenses(Vec::new()));
    app.handle_lsp_event(crate::lsp::LspEvent::InlayHints(Vec::new()));
    app.handle_lsp_event(crate::lsp::LspEvent::FoldingRanges(Vec::new()));
    app.handle_lsp_event(crate::lsp::LspEvent::SelectionRanges(Vec::new()));
    app.handle_lsp_event(crate::lsp::LspEvent::Highlights(Vec::new()));
    app.handle_lsp_event(crate::lsp::LspEvent::InlineCompletion {
        path: file.clone(),
        items: Vec::new(),
    });
    app.handle_lsp_event(crate::lsp::LspEvent::Diagnostics(file.clone()));

    // 2. `open_dashboard` called twice cancels the previous background scan; also with root="/".
    app.open_dashboard();
    app.open_dashboard();
    app.info = None;
    let saved_root = std::mem::replace(&mut app.root, std::path::PathBuf::from("/"));
    app.open_dashboard();
    app.root = saved_root;
    app.info = None;

    // 3. `save_macro` empty name guard & `PromptKind::SaveMacro` via `accept_prompt`.
    app.save_macro("");
    app.prompt = Some(super::Prompt::new(
        super::PromptKind::SaveMacro,
        "Macro:".to_string(),
    ));
    app.accept_prompt();

    // 4. `dir_size` and `count_files` with pre-cancelled flag and missing path.
    let cancelled = std::sync::atomic::AtomicBool::new(true);
    assert_eq!(super::dir_size(&dir, &cancelled), 0);
    assert_eq!(super::count_files(&dir, &cancelled), 0);
    let active = std::sync::atomic::AtomicBool::new(false);
    assert_eq!(super::dir_size(&dir.join("missing"), &active), 0);
    assert_eq!(super::count_files(&dir.join("missing"), &active), 0);

    // 5. `comment_banner` fallback `"#"` on untitled/unknown buffer.
    let unknown = dir.join("plain.unknownext");
    std::fs::write(&unknown, "hello\n").unwrap();
    app.open_path(&unknown, false);
    app.run_action("edit.comment_banner");

    // 6. `refresh_spellcheck` & `app/ai.rs` on an image tab hit `chunks == None` and `status.ai_no_input`.
    #[cfg(feature = "image")]
    {
        let picker = super::ImagePicker::halfblocks();
        let proto = picker.new_resize_protocol(image::DynamicImage::new_rgb8(4, 4));
        app.editor.open_image(&dir.join("tiny.png"), proto);
        assert!(app.editor.active_tab().unwrap().is_image());
        app.speller = Some(
            crate::spellcheck::SpellChecker::from_strings("SET UTF-8\n", "1\nhello\n").unwrap(),
        );
        app.settings.typing.spellcheck = true;
        app.refresh_spellcheck();
        App::persist_user_word("");
        app.open_spell_suggest();
        app.autocomplete(true);

        // 6b. `app/ai.rs`: image-tab `status.ai_no_input` guards, `AiDest::Db` failure,
        //     and HTTP provider with custom `ai_model` & missing API key.
        #[cfg(feature = "ai")]
        {
            app.settings.ai = "on".into();
            app.ai_replace_text("prompt", "Annotate");
            assert_eq!(app.status, t!("status.ai_no_input").to_string());
            app.ai_begin_edit_with_instruction();
            assert_eq!(app.status, t!("status.ai_no_input").to_string());
            app.ai_generate_doc_comment();
            assert_eq!(app.status, t!("status.ai_no_input").to_string());
            assert!(app.spawn_ai("prompt", "   ").is_none());

            #[cfg(feature = "sql")]
            {
                app.db = Some(crate::db::Browser::new(Vec::new()));
                let (_tx, rx) = std::sync::mpsc::channel();
                let ar = super::AiReplace {
                    rx,
                    dest: super::AiDest::Db,
                    label: "SQL".into(),
                };
                app.report_ai_failure(&ar, Some("failed"));
                app.db = None;
            }

            // OpenAI provider with explicit `ai_model` and failing key command hits L471, L497-501.
            app.settings.ai_provider = "openai".into();
            app.settings.ai_model = "gpt-test".into();
            app.settings.ai_api_key_command = "false".into();
            // A dead loopback endpoint: never the real provider, even if a
            // key turns up in the keyring.
            app.settings.ai_endpoint = "http://127.0.0.1:1/v1/chat/completions".into();
            let rx = app.spawn_ai("p", "hello").unwrap();
            let _ = rx.recv_timeout(std::time::Duration::from_secs(2));
        }
    }

    // 7. Closed / no-tab guards across `app.rs` & `app/ai.rs` handlers.
    app.editor.tabs.clear();
    #[cfg(feature = "ai")]
    {
        app.ai_replace_text("p", "l");
        app.ai_begin_edit_with_instruction();
        app.ai_generate_doc_comment();
    }
    app.autocomplete(true);
    app.open_spell_suggest();
    app.maybe_complete_wiki_link();
    app.save_edit_bytes();
    app.apply_wgrep_confirm();
    let k = code(KeyCode::Enter);
    let m = left_click(0, 0);
    app.welcome_key(k);
    app.search_key(k);
    app.search_mouse(m);
    app.confirm_key(k);
    app.replace_confirm_key(k);
    let _ = app.try_tool_dialog_mouse(m);
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "one coverage sweep over a single App"
)]
fn wave_c_modal_git_search_terminal_picker_and_ui_branches() {
    let dir = temp("cov5-wave-c");
    let file = dir.join("sample.rs");
    std::fs::write(&file, "line one\nline two\nline three\n").unwrap();
    let mut app = app_at(&dir);
    app.open_path(&file, false);

    // 1. `ui/search.rs`: `ui.preview_beyond` (match past EOF) + `ui.goto_definition` (`STATIC_RESULTS`).
    let mut ws = crate::workspace_search::WorkspaceSearch::new(false);
    ws.flags.insert(super::WorkspaceFlags::STATIC_RESULTS);
    ws.hits.push(super::Hit {
        path: file.clone(),
        rel: "sample.rs".into(),
        line: 999,
        col: 1,
        display: "sample.rs:999".into(),
        text: "ghost".into(),
    });
    app.workspace_search = Some(ws);
    let _ = draw_app(&mut app, 100, 24);
    app.workspace_search = None;

    // 2. `ui/picker_panels.rs`: nerd palette grid padding (`NERD_CELL_W`) & x11 empty `selected_color`.
    app.run_action("tools.nerd_font_picker");
    for c in "nf-fa-home".chars() {
        app.nerd_key(key(c));
    }
    let _ = draw_app(&mut app, 80, 16);
    app.info = None;

    app.run_action("tools.x11_colors");
    for c in "zzzno999".chars() {
        app.x11_key(key(c));
    }
    let _ = draw_app(&mut app, 80, 16);
    app.x11_panel = None;

    // 3. `ui/terminal.rs`: `ui.terminal_capture_off` + `ui.terminal_scrolled` (via scrollback).
    #[cfg(all(unix, feature = "terminal"))]
    {
        let mut t1 = crate::terminal::Terminal::open_command(
            std::path::Path::new("/bin/sh"),
            &["-c", "for i in 1 2 3 4 5 6 7 8 9 10; do echo row$i; done"],
            &dir,
            4,
            40,
            100,
        )
        .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(80));
        t1.set_capture(false);
        t1.scroll_by(1);
        app.terminals.push(t1);
        app.terminals.set_shown(true);
        let _ = draw_app(&mut app, 80, 16);
        app.terminals.set_shown(false);
    }

    // 4. `app/modal.rs`: VisualLine Left/Right, operator pending `d` + Right, Insert wants_key,
    //    and `vi_undo_redo` / `vi_undo_chronological` on read-only tab (`status.read_only_blocked`).
    app.settings.subsystems.modal_engine = true;
    app.modal_mode = vix_modal::Mode::Insert;
    assert!(!app.modal_key(key('a')));
    app.modal_mode = vix_modal::Mode::Normal;
    app.on_key(key('V'));
    app.on_key(code(KeyCode::Right));
    app.on_key(code(KeyCode::Left));
    app.on_key(code(KeyCode::Esc));
    app.on_key(key('d'));
    app.on_key(code(KeyCode::Right));
    app.editor.active_tab_mut().unwrap().read_only = true;
    app.vi_undo_redo(true, 1);
    assert_eq!(app.status, t!("status.read_only_blocked").to_string());
    app.on_key(key('g'));
    app.on_key(key('-'));
    assert_eq!(app.status, t!("status.read_only_blocked").to_string());
    app.editor.active_tab_mut().unwrap().read_only = false;
    app.settings.subsystems.modal_engine = false;

    // 5. `app/git.rs`: `git_status_scoped` whole-repo (`pathspec == None`) & `blame` on `"/"`.
    #[cfg(feature = "git")]
    let mut gapp = {
        let repo = temp("cov5-wave-c-git");
        crate::git::run(&repo, &["init"]).unwrap();
        app_at(&repo)
    };
    #[cfg(feature = "git")]
    {
        gapp.run_action("git.status_workspace");
        gapp.editor.active_tab_mut().unwrap().path = Some(std::path::PathBuf::from("/"));
        gapp.run_action("git.blame");
        assert_eq!(gapp.status, t!("status.blame_no_file").to_string());
        assert!(gapp.warn_commit_signing_blocked(true));
        assert!(!gapp.warn_commit_signing_blocked(false));
    }

    // 6. `ui/file_browser.rs`: > viewport entries renders the scrollbar (`show_bar == true`).
    let fb_dir = temp("cov5-fb-scroll");
    for i in 0..20 {
        std::fs::write(fb_dir.join(format!("file_{i:02}.txt")), "x").unwrap();
    }
    let mut fb_app = app_at(&fb_dir);
    fb_app.run_action("file.browse");
    let _ = draw_app(&mut fb_app, 80, 12);
    fb_app.file_browser = None;

    // 7. `app/crash_report.rs`: confirming ReportCrash with empty paths & unknown key.
    app.confirm = Some(Confirm {
        kind: ConfirmKind::ReportCrash,
        message: "Report crash?".into(),
        paths: Vec::new(),
    });
    assert!(app.crash_confirm_key(key('x')));
    assert!(app.crash_confirm_key(key('y')));
    assert!(app.confirm.is_none());

    // 8. `ui/lsp_popups.rs`: cursor near bottom of short viewport places completion & hover ABOVE cursor.
    let tall = (0..12)
        .map(|i| format!("let v{i} = {i};"))
        .collect::<Vec<_>>()
        .join("\n");
    let tall_file = dir.join("tall.rs");
    std::fs::write(&tall_file, &tall).unwrap();
    app.open_path(&tall_file, false);
    app.editor
        .active_tab_mut()
        .unwrap()
        .editor
        .set_cursor(tall.len());
    let mut ci = crate::lsp_core::CompletionItem::default();
    ci.label = "above_item".into();
    ci.insert_text = "above_item".into();
    app.completion = Some(super::completion::CompletionPopup::new(
        vec![ci],
        false,
        0,
        "",
    ));
    let _ = draw_app(&mut app, 80, 14);
    app.completion = None;
    app.hover = Some(super::HoverPopup {
        text: "hover\nabove\ncursor".into(),
    });
    let _ = draw_app(&mut app, 80, 14);
    app.hover = None;

    // 9. `ui/choosers.rs`: git panel scoped to `PathScope::Dir` shows `<dir>/` suffix.
    #[cfg(feature = "git")]
    {
        gapp.run_action("git.status");
        gapp.git_panel_scope = crate::git::PathScope::dir("sub");
        let _ = draw_app(&mut gapp, 80, 16);
        gapp.git_panel = None;
    }
}

#[test]
#[allow(clippy::too_many_lines, reason = "multi-scenario coverage test")]
fn wave_d2_tui_branches() {
    let dir = temp("cov5-wave-d2");
    let mut app = app_at(&dir);

    // 1. `picker_panels.rs`: out-of-range nerd/x11 selection + theme save failure.
    app.run_action("tools.nerd_palette");
    app.info.nerd_palette_mut().unwrap().selected = usize::MAX;
    app.on_key(code(KeyCode::Enter));
    app.info = None;

    app.run_action("tools.x11_colors");
    app.x11_panel.as_mut().unwrap().selected = usize::MAX;
    app.on_key(code(KeyCode::Enter));
    app.flags.insert(AppFlags::THEME_EDITOR_PICKING);
    app.on_key(code(KeyCode::Enter));
    app.flags.remove(AppFlags::THEME_EDITOR_PICKING);
    app.x11_panel = None;

    // `save_theme_as` with a path separator fails `std::fs::write`.
    app.open_theme_editor();
    app.save_theme_as("nonexistent-subdir/bad");
    app.close_theme_editor();

    // 2. `command_palette.rs`: recents boost for menu + catalog commands,
    //    `workspace_symbol_entries` hitting MAX_RESULTS (200), and image preview = None.
    app.command_recents = vec![
        "cursor_down".into(),
        "tools.system_info".into(),
        "view.theme".into(),
    ];
    let _ = app.palette_entries(crate::palette::Mode::Commands, "");
    let _ = app.palette_entries(crate::palette::Mode::Commands, "down");
    let _ = app.palette_entries(crate::palette::Mode::Commands, "system");

    let many_syms = dir.join("many.rs");
    let mut body = String::new();
    for i in 0..210 {
        let _ = std::fmt::Write::write_fmt(&mut body, format_args!("fn f{i}() {{}}\n"));
    }
    std::fs::write(&many_syms, body).unwrap();
    app.file_index = vec![many_syms.clone(), many_syms];
    let ws = app.palette_entries(crate::palette::Mode::WorkspaceSymbols, "f");
    assert_eq!(ws.len(), 200);

    // Non-UTF-8 cowork path exercises `palette_rel`'s `None` arm on Unix.
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let bad = std::ffi::OsStr::from_bytes(b"cowork:\xff/a.rs");
        app.file_index = vec![std::path::PathBuf::from(bad)];
        let entries = app.palette_entries(crate::palette::Mode::Files, "");
        assert_eq!(entries.len(), 1);
    }

    // 3. `modal.rs`: `d<Left>`, unknown `g` suffix, read-only modal edit, macro switch tab.
    app.settings.keymap = "vi".into();
    app.settings.subsystems.modal_engine = true;
    app.reset_keymap_modes();
    buffer_with(&mut app, "abcdef\n", 3);
    app.on_key(key('d'));
    app.on_key(code(KeyCode::Left));
    app.on_key(key('g'));
    app.on_key(key('Z'));
    // `g-` and `g+` on a fresh buffer with no history hit the `None => break` guard.
    app.on_key(key('g'));
    app.on_key(key('-'));
    app.on_key(key('g'));
    app.on_key(key('+'));
    // Start recording a macro in tab 0, switch to a new tab, stop recording.
    app.on_key(key('q'));
    app.on_key(key('a'));
    app.editor.new_tab_with_content("second\n");
    app.on_key(key('q'));
    app.settings.subsystems.modal_engine = false;
    app.settings.keymap = "apple".into();
    app.reset_keymap_modes();

    // 4. `app.rs`: 2-char jump label prefix keeps `self.jump` open.
    app.jump = Some(super::JumpMode {
        labels: vec![("aa".into(), 0), ("ab".into(), 1)],
        typed: String::new(),
    });
    app.on_key(key('a'));
    assert!(app.jump.is_some());
    app.jump = None;

    // 6. `oc/workspace.rs`: devcontainer confirm + missing CLI + fake podman CLI.
    #[cfg(feature = "oc")]
    {
        let dc_dir = temp("cov5-devcontainer");
        std::fs::create_dir_all(dc_dir.join(".devcontainer")).unwrap();
        std::fs::write(
            dc_dir.join(".devcontainer/devcontainer.json"),
            r#"{"name":"demo"}"#,
        )
        .unwrap();
        let mut dc_app = app_at(&dc_dir);
        dc_app.remote.devcontainer_cli = None;
        dc_app.oc_devcontainer_reopen();
        // Confirm with empty CLI exercises `devcontainer_up`'s missing-CLI branch.
        dc_app.confirm = Some(Confirm {
            message: "up?".into(),
            paths: vec![dc_dir.join(".devcontainer/devcontainer.json")],
            kind: ConfirmKind::DevcontainerUp,
        });
        dc_app.remote.devcontainer_prompt_at = None;
        dc_app.devcontainer_confirm_key(key('y'));
        // Fake CLI returning valid container JSON with an invalid container id exercises
        // the `podman` + `parse_up` + `bad` error closure in `devcontainer_up`.
        let fake_cli = dc_dir.join("fake-devcontainer.sh");
        std::fs::write(
            &fake_cli,
            "#!/bin/sh\nprintf '{\"outcome\":\"success\",\"containerId\":\";bad\",\"remoteWorkspaceFolder\":\"/w\",\"remoteUser\":\"u\"}\\n'\n",
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = std::fs::metadata(&fake_cli).unwrap().permissions();
            perms.set_mode(0o755);
            std::fs::set_permissions(&fake_cli, perms).unwrap();
        }
        dc_app.settings.oc_engine = "podman".into();
        dc_app.remote.devcontainer_cli = Some(fake_cli);
        dc_app.confirm = Some(Confirm {
            message: "up?".into(),
            paths: vec![dc_dir.join(".devcontainer/devcontainer.json")],
            kind: ConfirmKind::DevcontainerUp,
        });
        dc_app.devcontainer_confirm_key(key('y'));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while dc_app.remote_busy() && std::time::Instant::now() < deadline {
            dc_app.poll_remote();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
}

#[test]
#[allow(clippy::too_many_lines, reason = "multi-scenario coverage test")]
fn wave_e_tui_git_im_ai_and_ui_branches() {
    let dir = temp("cov5-wave-e");
    let mut app = app_at(&dir);

    // 1. `app/git.rs`: `git_log_key` navigation (Up/Down/PageUp/PageDown/Esc),
    //    `branch_key` Up/Down/Esc, `git_edit_description`, and `git.commit_ai` with empty diff.
    #[cfg(feature = "git")]
    {
        let repo = temp("cov5-wave-e-git");
        crate::git::run(&repo, &["init"]).unwrap();
        let mut gapp = app_at(&repo);
        gapp.git_log = Some(crate::git::LogPanel::new(
            vec![
                crate::git::LogEntry {
                    sha: "1111111111111111111111111111111111111111".into(),
                    abbrev: "1111111".into(),
                    date: "2026-11-30".into(),
                    author: "a".into(),
                    subject: "first".into(),
                },
                crate::git::LogEntry {
                    sha: "2222222222222222222222222222222222222222".into(),
                    abbrev: "2222222".into(),
                    date: "2026-11-30".into(),
                    author: "a".into(),
                    subject: "second".into(),
                },
            ],
            crate::git::LogScope::Repo,
        ));
        for k in [
            code(KeyCode::Down),
            code(KeyCode::Up),
            code(KeyCode::PageDown),
            code(KeyCode::PageUp),
            code(KeyCode::Esc),
        ] {
            gapp.git_log_key(k);
        }
        assert!(gapp.git_log.is_none());
        gapp.chooser = Some(crate::app::chooser::Chooser::Branch(super::BranchChooser {
            branches: vec!["main".into(), "dev".into()],
            selected: 0,
            merge: false,
            gutter: false,
        }));
        gapp.branch_key(code(KeyCode::Up));
        gapp.branch_key(code(KeyCode::Down));
        gapp.branch_key(code(KeyCode::Esc));
        assert!(gapp.chooser.is_none());
        gapp.git_edit_description("test repo desc");
        #[cfg(feature = "ai")]
        {
            // Staging an empty file satisfies `require_staged()` while `staged_diff` is empty.
            let empty_f = repo.join("empty.txt");
            std::fs::write(&empty_f, "").unwrap();
            crate::git::run(&repo, &["add", "empty.txt"]).unwrap();
            gapp.settings.ai = "on".into();
            gapp.settings.ai_command = "cat".into();
            gapp.run_action("git.status");
            gapp.on_key(key('g'));
            gapp.ai_replace = None;
            gapp.git_panel = None;
        }
    }

    // 2. `app/ai.rs`: `ai.explain` on an empty buffer hits `status.ai_no_input`.
    #[cfg(feature = "ai")]
    {
        app.settings.ai = "on".into();
        app.settings.ai_command = "cat".into();
        buffer_with(&mut app, "", 0);
        app.run_action("ai.explain");
        assert_eq!(app.status, t!("status.ai_no_input").to_string());
    }

    // 3. `app/im_threads.rs`: jumping to a thread outside root hits `status.im_ref_outside`.
    #[cfg(feature = "im")]
    {
        let th = vix_im::thread::Thread::new("ext-1", "../outside.rs", &["line 1"], 1, 1).unwrap();
        app.im.threads.threads.push(th);
        app.im_dialog = Some(crate::app::im::ImDialog::Threads {
            ids: vec!["ext-1".into()],
            selected: 0,
        });
        app.on_key(code(KeyCode::Enter));
        assert_eq!(
            app.status,
            t!("status.im_ref_outside", reference = "../outside.rs").to_string()
        );
    }

    // 4. `ui/picker_panels.rs`: Nerd palette scrolled to final partial row pads empty cells,
    //    and theme editor draws a cleared color slot as `··`.
    app.run_action("tools.nerd_palette");
    let np = app.info.nerd_palette_mut().unwrap();
    np.selected = np.len().saturating_sub(1);
    let _ = draw_app(&mut app, 80, 14);
    app.info = None;

    app.open_theme_editor();
    app.theme_editor.as_mut().unwrap().theme.menu_bar.foreground = None;
    let _ = draw_app(&mut app, 80, 14);
    app.close_theme_editor();

    // 5. `ui/edit_surfaces.rs`: small viewport rendering for bytes/table/value/outline surfaces.
    let raw = dir.join("e.bin");
    std::fs::write(&raw, (0..128u8).collect::<Vec<_>>()).unwrap();
    app.open_binary_file(&raw);
    let _ = draw_app(&mut app, 40, 8);
    let csv = dir.join("e.csv");
    std::fs::write(&csv, "a,b,c\n1,2,3\n4,5,6\n7,8,9\n").unwrap();
    app.open_path(&csv, false);
    app.run_action("tools.edit_table");
    let _ = draw_app(&mut app, 30, 8);
    let yml = dir.join("e.yaml");
    std::fs::write(&yml, "a:\n  b: 1\n  c: 2\nd:\n  e: 3\n").unwrap();
    app.open_path(&yml, false);
    app.run_action("tools.edit_value");
    let _ = draw_app(&mut app, 30, 8);
    let md = dir.join("e.md");
    std::fs::write(&md, "# A\n## B\n### C\n# D\n## E\n").unwrap();
    app.open_path(&md, false);
    app.run_action("tools.edit_outline");
    let _ = draw_app(&mut app, 30, 8);
}

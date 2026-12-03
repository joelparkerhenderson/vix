//! Defensive boundary & closed-panel/no-tab/image/read-only contract tests (Wave F).

use super::{App, Focus};
use crate::settings::Settings;
use std::path::PathBuf;
use vix_input::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

fn temp(tag: &str) -> PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let p = vix_fileops::user_dirs::temp_dir()
        .join(format!("vix-cov6-{tag}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn app_at(dir: &std::path::Path) -> App {
    let mut app = App::new(dir.to_path_buf(), Settings::default());
    app.settings_path = Some(dir.join("settings.toml"));
    app
}

fn k(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn kc(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)
}

fn kctrl(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
}

/// The ids of the open overlays, bottom first.
fn open_overlay_ids(app: &App) -> Vec<super::overlays::OverlayId> {
    app.open_overlays().map(|o| o.id).collect()
}

/// The names in `dir`, sorted.
fn listing(dir: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir).map_or_default(|rd| {
        rd.filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect()
    });
    names.sort();
    names
}

fn m(kind: MouseEventKind) -> MouseEvent {
    MouseEvent {
        kind,
        column: 2,
        row: 2,
        modifiers: KeyModifiers::NONE,
    }
}

/// Org/node commands and the keymaps' bare edit names (`duplicate`, …) are
/// refused in a read-only buffer, as `edit.*` is.
#[test]
fn org_node_and_bare_edits_leave_a_read_only_buffer_alone() {
    let dir = temp("ro-org");
    let mut app = app_at(&dir);
    for id in [
        "org.demote",
        "org.cycle_todo",
        "org.priority.up",
        "org.new_heading",
        "org.footnote",
        "org.archive.tag",
        "node.nodeify",
        "node.extract_subtree",
        "duplicate",
        "delete_line",
    ] {
        app.editor.tabs.clear();
        app.editor.new_tab_with_content("* Heading\nbody\n");
        app.editor.active_tab_mut().unwrap().read_only = true;
        app.status.clear();
        app.run_action(id);
        assert_eq!(app.editor.tabs[0].text(), "* Heading\nbody\n", "{id}");
        assert_eq!(
            app.status,
            t!("status.read_only_blocked").to_string(),
            "{id}"
        );
    }
    // Nothing was written next to the buffer either (extract_subtree makes a file).
    assert_eq!(listing(&dir), Vec::<String>::new());
}

/// Every panel key handler must be a safe no-op when its panel is closed (`None`)
/// and/or when no editor tab is open.
#[test]
#[allow(clippy::too_many_lines, reason = "multi-scenario coverage test")]
fn closed_panel_key_handlers_are_safe_noops() {
    let dir = temp("closed-keys");
    let mut app = app_at(&dir);
    app.editor.tabs.clear();
    app.welcome = None;
    let files_before = listing(&dir);
    let focus = app.focus;

    let keys = [
        k(KeyCode::Up),
        k(KeyCode::Down),
        k(KeyCode::Left),
        k(KeyCode::Right),
        k(KeyCode::PageUp),
        k(KeyCode::PageDown),
        k(KeyCode::Home),
        k(KeyCode::End),
        k(KeyCode::Enter),
        k(KeyCode::Tab),
        k(KeyCode::BackTab),
        k(KeyCode::Backspace),
        k(KeyCode::Delete),
        k(KeyCode::Esc),
        k(KeyCode::F(12)),
        kc('a'),
        kc('c'),
        kc('d'),
        kc('e'),
        kc('g'),
        kc('i'),
        kc('n'),
        kc('q'),
        kc('r'),
        kc('s'),
        kc('u'),
        kc('v'),
        kc('x'),
        kc('y'),
        kc(' '),
        kc('1'),
        kctrl('s'),
        kctrl('f'),
        kctrl('r'),
        kctrl('c'),
        kctrl('a'),
        kctrl('k'),
    ];

    for key in keys {
        app.ai_diff_key(key);
        app.ai_panel_key(key);
        app.ascii_key(key);
        app.bottomdock_key(key);
        app.branch_key(key);
        app.calculator_key(key);
        app.calendar_key(key);
        app.capture_chooser_key(key);
        app.choice_list_key(key);
        app.clipboard_key(key);
        app.clock_key(key);
        app.code_action_key(key);
        app.color_converter_key(key);
        app.column_view_key(key);
        let _ = app.completion_key(key);
        app.confirm_key(key);
        app.conflict_list_key(key);
        app.contacts_key(key);
        app.context_menu_key(key);
        app.cowork_terminal_key(key);
        let _ = app.crash_confirm_key(key);
        app.dashboard_key(key);
        app.db_key(key);
        app.debug_panel_key(key);
        app.dialog_key(key);
        app.diff_view_key(key);
        app.dir_edit_confirm_key(key);
        app.edit_bytes_key(key);
        app.edit_outline_key(key);
        app.edit_sql_key(key);
        app.edit_table_key(key);
        app.edit_value_key(key);
        app.encoding_key(key);
        app.fhir_bundle_key(key);
        app.file_browser_key(key);
        app.file_info_key(key);
        let _ = app.ghost_key(key);
        app.git_graph_key(key);
        app.git_log_key(key);
        app.git_panel_key(key);
        app.git_rebase_key(key);
        app.help_key(key);
        app.hl7_key(key);
        app.hot_exit_confirm_key(key);
        app.html_key(key);
        app.http_confirm_key(key);
        app.http_env_key(key);
        app.im_dialog_key(key);
        app.im_key(key);
        app.jump_key(key);
        app.jupyter_confirm_key(key);
        app.keybinding_editor_key(key);
        app.large_file_key(key);
        app.location_key(key);
        app.lsp_status_key(key);
        app.macro_key(key);
        app.markdown_preview_key(key);
        app.markdown_toc_key(key);
        app.media_type_key(key);
        app.menu_key(key);
        app.messages_key(key);
        let _ = app.modal_insert_key(key);
        let _ = app.modal_key(key);
        app.nerd_key(key);
        app.oc_key(key);
        let _ = app.org_table_key(key);
        app.org_view_key(key);
        app.outline_key(key);
        app.palette_key(key);
        app.paste_key(key);
        app.plugin_chooser_key(key);
        app.pomodoro_key(key);
        app.prompt_key(key);
        app.ps_key(key);
        app.qr_key(key);
        app.qrcode_key(key);
        app.recent_key(key);
        app.refile_chooser_key(key);
        app.regex_tester_key(key);
        app.remote_confirm_key(key);
        app.replace_confirm_key(key);
        app.script_chooser_key(key);
        app.script_trust_key(key);
        app.search_key(key);
        app.snippets_key(key);
        app.spell_suggest_key(key);
        app.sr_key(key);
        app.stash_chooser_key(key);
        app.system_info_key(key);
        app.tasks_key(key);
        app.terminal_key(key);
        app.text_info_key(key);
        app.theme_editor_key(key);
        app.todo_tree_key(key);
        app.undo_tree_key(key);
        app.unit_converter_key(key);
        app.unsaved_key(key);
        app.vcard_key(key);
        app.welcome_key(key);
        app.wgrep_confirm_key(key);
        app.workspace_chooser_key(key);
        app.workspace_search_key(key);
        app.worktree_chooser_key(key);
        app.x11_key(key);
    }
    // No closed panel opened anything, made a tab, asked a question or
    // moved focus.
    assert_eq!(open_overlay_ids(&app), Vec::new());
    assert!(app.editor.tabs.is_empty());
    assert!(app.prompt.is_none() && app.confirm.is_none());
    assert_eq!(app.focus, focus);

    // Save-surface helpers with no open surface / no active tab are safe no-ops.
    app.save_edit_table();
    app.save_edit_outline();
    #[cfg(feature = "sql")]
    app.save_edit_sql();
    app.save_edit_value();
    app.save_edit_bytes();
    app.process_paste();
    app.autocomplete(true);
    app.autocomplete(false);
    let _ = app.expand_snippet_prefix();
    let _ = app.expand_postfix();
    let _ = app.refresh_compare();
    app.refresh_spellcheck();
    app.apply_wgrep_confirm();
    app.reset_selected_keybinding();
    app.accept_rebind_key("a");
    app.save_theme_as("demo");
    app.wait_for_git_refresh();
    app.poll_ai_replace();
    app.pomodoro_primary();
    // With nothing open, none of the save helpers wrote into the workspace.
    assert_eq!(listing(&dir), files_before);
    assert!(app.editor.tabs.is_empty());

    // Subsystem actions that return immediately when no tab is open / LSP is off / not a repo.
    app.settings.subsystems.lsp_enabled = false;
    for id in [
        "file.save",
        "file.save_as",
        "file.close",
        "file.reopen_with_encoding",
        "lsp.hover",
        "lsp.references",
        "lsp.document_symbols",
        "lsp.code_action",
        "lsp.complete",
        "lsp.signature_help",
        "lsp.highlight",
        "lsp.expand_selection",
        "lsp.shrink_selection",
        "lsp.linked_edit",
        "lsp.format",
        "lsp.rename",
        "lsp.restart",
        "lsp.show_log",
        "lsp.organize_imports",
        "nav.goto_definition",
        "nav.goto_declaration",
        "nav.goto_implementation",
        "nav.goto_type_definition",
        "nav.peek_definition",
        "nav.next_issue",
        "nav.prev_issue",
        "git.blame",
        "git.diff_head",
        "git.diff_index",
        "git.open_at_revision",
        "run.toggle_breakpoint",
    ] {
        app.editor.tabs.clear();
        app.prompt = None;
        app.confirm = None;
        app.run_action(id);
        // A file or LSP action with no tab and LSP off opens no buffer.
        assert!(app.editor.tabs.is_empty(), "{id} opened a tab");
    }
    assert_eq!(listing(&dir), files_before);
}

/// Every panel mouse handler must be a safe no-op when its panel is closed (`None`).
#[test]
fn closed_panel_mouse_handlers_are_safe_noops() {
    let dir = temp("closed-mouse");
    let mut app = app_at(&dir);
    app.editor.tabs.clear();
    app.welcome = None;
    let focus = app.focus;

    let events = [
        m(MouseEventKind::Down(MouseButton::Left)),
        m(MouseEventKind::Down(MouseButton::Right)),
        m(MouseEventKind::Drag(MouseButton::Left)),
        m(MouseEventKind::Up(MouseButton::Left)),
        m(MouseEventKind::ScrollUp),
        m(MouseEventKind::ScrollDown),
    ];

    for ev in events {
        app.ascii_mouse(ev);
        app.bottomdock_mouse(ev);
        app.branch_mouse(ev);
        app.calendar_mouse(ev);
        app.capture_chooser_mouse(ev);
        app.choice_list_mouse(ev);
        app.clipboard_mouse(ev);
        app.clock_mouse(ev);
        app.conflict_list_mouse(ev);
        app.contacts_mouse(ev);
        app.context_menu_mouse(ev);
        app.editor_mouse(ev);
        app.encoding_mouse(ev);
        app.explorer_mouse(ev);
        app.fhir_bundle_mouse(ev);
        app.file_browser_mouse(ev);
        app.file_info_mouse(ev);
        app.git_graph_mouse(ev);
        app.git_log_mouse(ev);
        app.git_panel_mouse(ev);
        app.git_rebase_mouse(ev);
        app.help_mouse(ev);
        app.hl7_mouse(ev);
        app.html_mouse(ev);
        app.http_env_mouse(ev);
        app.im_mouse(ev);
        app.keybinding_editor_mouse(ev);
        app.location_mouse(ev);
        app.lsp_status_mouse(ev);
        app.macro_mouse(ev);
        app.media_type_mouse(ev);
        app.messages_mouse(ev);
        app.nerd_mouse(ev);
        app.oc_mouse(ev);
        app.outline_mouse(ev);
        app.plugin_chooser_mouse(ev);
        app.recent_mouse(ev);
        app.refile_chooser_mouse(ev);
        app.script_chooser_mouse(ev);
        app.search_mouse(ev);
        app.snippets_mouse(ev);
        app.spell_suggest_mouse(ev);
        app.stash_chooser_mouse(ev);
        app.system_info_mouse(ev);
        app.tasks_mouse(ev);
        let _ = app.terminal_mouse(ev);
        app.text_info_mouse(ev);
        app.theme_editor_mouse(ev);
        app.todo_tree_mouse(ev);
        let _ = app.try_editor_drag_mouse(ev);
        let _ = app.try_modal_mouse(ev);
        let _ = app.try_overlay_mouse(ev);
        let _ = app.try_tool_dialog_mouse(ev);
        app.undo_tree_mouse(ev);
        app.vcard_mouse(ev);
        app.welcome_mouse(ev);
        app.workspace_chooser_mouse(ev);
        app.worktree_chooser_mouse(ev);
        app.x11_mouse(ev);
    }
    // Nothing was hit: no overlay opened, no tab, focus unchanged.
    assert_eq!(open_overlay_ids(&app), Vec::new());
    assert!(app.editor.tabs.is_empty());
    assert_eq!(app.focus, focus);
}

fn is_safe_swept_action(id: &str) -> bool {
    const BLOCKED_PREFIXES: &[&str] = &[
        "ai.",
        "acp.",
        "im.",
        "oc.",
        "db.",
        "cowork.",
        "remote.",
        "terminal.",
        "run.",
        "task.",
        "tasks.",
        "cmake.",
        "jupyter.",
        "http.",
        "fhir.",
        "script.",
        "scripts.",
        "plugin.",
        "plugins.",
        "git.",
        "jj.",
        "lsp.",
        "project.",
        "workspace.",
        "spell.",
        "tools.terminal",
        "tools.hl7_send",
        "vix.",
        "help.",
        "file.quit",
        "file.exit",
        "file.open_external",
        "file.new",
        "file.open",
        "file.save",
        "file.close",
        "file.browse",
        "file.recent",
        "file.tutor",
        "file.switch_project",
        "settings.",
        "view.theme",
        "view.locale",
        "view.zoom",
        "view.spellcheck",
        "tools.run",
        "tools.pipe",
        "tools.shell",
        "tools.system_info",
        "tools.test",
        "tools.todo_finder",
        "cmd.git_",
        "cmd.jj_",
        "cmd.lsp_",
        "cmd.open_",
        "cmd.toggle_spellcheck",
    ];
    if BLOCKED_PREFIXES.iter().any(|p| id.starts_with(p)) {
        return false;
    }
    if id.contains("copy") || id.contains("cut") || id.contains("paste") || id.contains("clipboard")
    {
        return false;
    }
    if id.contains("delete") || id.contains("trash") || id.contains("external") {
        return false;
    }
    true
}

fn collect_menu_actions(items: &[crate::menu::Item], out: &mut Vec<&'static str>) {
    for it in items {
        if !it.action.is_empty() && it.action != crate::menu::SEPARATOR {
            out.push(it.action);
        }
        if let Some(sub) = it.submenu {
            collect_menu_actions(sub, out);
        }
    }
}

fn all_safe_actions() -> Vec<&'static str> {
    let mut ids: Vec<&'static str> = Vec::new();
    for a in vix_action_catalog::CATALOG {
        ids.push(a.id);
    }
    for &(_, id) in crate::palette::COMMANDS {
        ids.push(id);
    }
    for m in crate::menu::menus() {
        collect_menu_actions(m.items, &mut ids);
    }
    ids.sort_unstable();
    ids.dedup();
    ids.retain(|id| is_safe_swept_action(id));
    ids
}

/// Every safe editor/navigation/org/tool action must handle:
/// 1. no open tabs (`tabs.is_empty()`),
/// 2. a read-only tab (`tab.read_only == true`),
/// 3. an image tab (`tab.is_image() == true`)
///    without panicking.
#[test]
fn safe_actions_handle_no_tabs_readonly_and_image_tabs() {
    let dir = temp("action-sweep");
    let actions = all_safe_actions();
    assert_ne!(actions.len(), 0);

    // 1. No active tab.
    let mut no_tab = app_at(&dir);
    no_tab.focus = Focus::Editor;
    for &id in &actions {
        no_tab.editor.tabs.clear();
        no_tab.prompt = None;
        no_tab.confirm = None;
        no_tab.dialog = None;
        no_tab.palette = None;
        no_tab.search = None;
        no_tab.workspace_search = None;
        no_tab.info = None;
        no_tab.chooser = None;
        no_tab.welcome = None;
        no_tab.run_action(id);
    }

    // 2. Read-only text tab: no action may change a read-only buffer.
    let ro_text = "* Heading\n| a | b |\nfoo bar\n";
    let mut ro = app_at(&dir);
    ro.focus = Focus::Editor;
    for &id in &actions {
        ro.editor.tabs.clear();
        ro.editor
            .new_tab_with_content("* Heading\n| a | b |\nfoo bar\n");
        ro.editor.active_tab_mut().unwrap().read_only = true;
        ro.prompt = None;
        ro.confirm = None;
        ro.dialog = None;
        ro.palette = None;
        ro.search = None;
        ro.workspace_search = None;
        ro.info = None;
        ro.chooser = None;
        ro.welcome = None;
        ro.run_action(id);
        // The buffer stays first (an action may add a tab after it, close
        // it, or toggle read-only off; none of those edits it).
        if let Some(tab) = ro.editor.tabs.first().filter(|t| t.read_only) {
            assert_eq!(tab.text(), ro_text, "{id} edited a read-only buffer");
        }
    }

    // 3. Image tab (valid 1x1 PNG).
    #[cfg(feature = "image")]
    {
        let png_path = dir.join("dot.png");
        let img = image::RgbaImage::from_pixel(1, 1, image::Rgba([255, 0, 0, 255]));
        img.save(&png_path).unwrap();
        let png_bytes = std::fs::read(&png_path).unwrap();
        let mut img_app = app_at(&dir);
        img_app.focus = Focus::Editor;
        for &id in &actions {
            img_app.editor.tabs.clear();
            img_app.open_path(&png_path, false);
            img_app.prompt = None;
            img_app.confirm = None;
            img_app.dialog = None;
            img_app.palette = None;
            img_app.search = None;
            img_app.workspace_search = None;
            img_app.info = None;
            img_app.chooser = None;
            img_app.welcome = None;
            img_app.run_action(id);
            // No action rewrites the image file behind an image tab.
            assert_eq!(
                std::fs::read(&png_path).unwrap(),
                png_bytes,
                "{id} wrote the image"
            );
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Wave G: read-only / no-tab panel insert guards, bad-regex search/replace
/// error branches, and no-tab / non-repo subsystem guards.
#[test]
fn wave_g_readonly_inserts_and_subsystem_guards() {
    let dir = temp("wave-g");
    let mut app = app_at(&dir);
    app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
    app.editor.new_tab_with_content("alpha\nbeta\n");
    app.editor.active_tab_mut().unwrap().read_only = true;

    // 1. Insert from every info/picker panel onto a read-only tab (insert_str returns false).
    app.run_action("tools.file_info");
    app.file_info_key(k(KeyCode::Enter));
    app.run_action("tools.text_info");
    app.text_info_key(k(KeyCode::Enter));
    app.run_action("tools.system_info");
    app.system_info_key(k(KeyCode::Enter));
    app.run_action("tools.ascii_table");
    app.ascii_key(k(KeyCode::Enter));
    app.run_action("tools.x11_colors");
    app.x11_key(k(KeyCode::Enter));
    app.run_action("tools.media_types");
    app.media_type_key(k(KeyCode::Enter));
    app.run_action("tools.nerd_fonts");
    app.nerd_key(k(KeyCode::Enter));

    // 2. Bad regex in find/replace & workspace search/replace.
    app.editor.active_tab_mut().unwrap().read_only = false;
    app.start_search(true);
    let s = app.search.as_mut().expect("search open");
    s.flags.insert(super::SearchFlags::REGEX);
    s.query = "[unclosed".into();
    s.replace = "x".into();
    app.replace_once();
    app.replace_all();
    app.end_search();

    app.open_workspace_search(true);
    let ws = app
        .workspace_search
        .as_mut()
        .expect("workspace search open");
    ws.flags.insert(super::WorkspaceFlags::REGEX);
    ws.query = "[unclosed".into();
    ws.replace = "x".into();
    app.run_workspace_search();
    assert!(!app.plan_text_replace(None));
    app.workspace_search = None;

    // 3. No-tab guards in lsp_dap / org / git / im / review / ide_parity.
    app.editor.tabs.clear();
    app.welcome = None;
    app.lsp_sync_active();
    app.apply_inlay_hints(&[]);
    app.apply_semantic_tokens(&[]);
    app.apply_document_highlights(&[]);
    app.apply_selection_range(&[]);
    app.apply_folding_ranges(&[]);
    app.run_action("org.refile");
    app.run_action("org.footnote");
    app.run_action("org.edit_src");
    app.run_action("org.columns.insert_dblock");
    app.run_action("org.columns.update_dblock");
    app.run_action("git.status");
    app.run_action("git.log");
    app.run_action("git.file_history");
    app.run_action("git.branches");
    app.run_action("git.stash");
    app.run_action("git.blame");
    app.run_action("git.stage_hunk");
    app.run_action("git.revert_hunk");
    app.run_action("git.next_hunk");
    app.run_action("git.prev_hunk");
    app.run_action("git.next_conflict");
    app.run_action("git.prev_conflict");
    app.run_action("git.conflict_list");
    app.run_action("git.review");
    app.run_action("im.open");
    app.im_key(k(KeyCode::Enter));
    app.im_key(kc('r'));
    app.im_key(kc('d'));
    app.im_key(kc('e'));
    app.im_key(k(KeyCode::Esc));

    // 4. Ghost-text overlay draw edge cases (soft-wrap, multiline ellipsis, zero-width char, clip).
    app.editor.new_tab_with_content("hi");
    app.editor.active_tab_mut().unwrap().editor.set_cursor(2);
    let rev = app.editor.active_tab().unwrap().editor.revision();
    app.ghost.ghost = crate::lsp::ghost::Ghost::new("a\u{0301}bcdefghij\nsecond line", rev, 2);
    let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(10, 6)).unwrap();
    term.draw(|f| crate::ui::draw(&mut app, f)).unwrap();
    // Soft-wrap suppresses ghost overlay.
    app.editor
        .active_tab_mut()
        .unwrap()
        .editor
        .set_soft_wrap(true);
    term.draw(|f| crate::ui::draw(&mut app, f)).unwrap();
    // Out-of-view cursor suppresses ghost overlay.
    app.editor
        .active_tab_mut()
        .unwrap()
        .editor
        .set_soft_wrap(false);
    app.editor.active_tab_mut().unwrap().editor.set_offset_y(10);
    term.draw(|f| crate::ui::draw(&mut app, f)).unwrap();

    // 5. Git graph with non-empty query rendered.
    let mut g = crate::git_graph::Panel::new(Vec::new(), Vec::new(), true);
    g.query = "fix".into();
    app.git_graph = Some(g);
    term.draw(|f| crate::ui::draw(&mut app, f)).unwrap();
    app.git_graph = None;

    let _ = std::fs::remove_dir_all(&dir);
}

/// Wave I2: exercise trivial `Default`, `is_empty`, `modulo`, and helper
/// entry points across member crates and `tui/src/geo.rs`.
#[test]
fn wave_i2_zero_hit_defaults_and_helpers() {
    use crate::geo::Geo as _;

    // Geo::modulo (normal & zero divisor).
    assert_eq!(10usize.modulo(3), 1);
    assert_eq!(10usize.modulo(0), 0);
    assert_eq!(10u16.modulo(3), 1);
    assert_eq!(10u16.modulo(0), 0);

    // Panel Default impls.
    let _ = crate::calendar_panel::Calendar::default();
    let _ = crate::clock_panel::Clock::default();
    let _ = crate::html_character_picker::Panel::default();
    let _ = crate::x11_color_picker::Panel::default();

    // Panel / model `is_empty` impls.
    let fi = crate::file_information_panel::Panel::open(
        &crate::file_information_panel::FileInfo::default(),
    );
    assert!(!fi.is_empty());
    let out = crate::outline_panel::Outline::new(Vec::new());
    assert!(out.is_empty());
    let dir = temp("wave-i2");
    let mut app = app_at(&dir);
    app.open_theme_editor();
    assert!(!app.theme_editor.as_ref().unwrap().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
    let vc = crate::vcard_panel::Panel::open(crate::vcard_parser::Vcard::default());
    assert!(vc.is_empty());
    let co = crate::git::CodeOwners::parse("");
    assert!(co.is_empty());

    // `vix-im` case mapping setter & `vix-theme-model` background setter.
    let mut im = vix_im::Inbox::new("me", vix_im::CaseMapping::Ascii);
    im.set_case_mapping(vix_im::CaseMapping::Rfc1459);
    crate::theme_model::background::set_detected(None);
}

/// Wave I4: subsystem edge branches in `ide_parity`, `lsp_file_ops`, `debug_panel`,
/// `helix`, `modal`, `ai`, and `compare`.
#[test]
fn wave_i4_app_subsystems_edge_branches() {
    let dir = temp("wave-i4");
    let mut app = app_at(&dir);
    app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);

    // 1. `ide_parity`: cleanup on read-only & image tabs, local_history on untitled tab,
    //    `preview_selected_code_action` with out-of-range index.
    app.editor.new_tab_with_content("  hello  \n\n\n");
    app.editor.active_tab_mut().unwrap().read_only = true;
    app.run_action("edit.cleanup");
    app.editor.active_tab_mut().unwrap().read_only = false;
    app.run_action("file.local_history");
    #[cfg(feature = "image")]
    {
        let png_path = dir.join("tiny.png");
        image::RgbaImage::from_pixel(1, 1, image::Rgba([0, 0, 0, 255]))
            .save(&png_path)
            .unwrap();
        app.open_path(&png_path, false);
        app.run_action("edit.cleanup");
    }
    app.code_actions = Some(super::CodeActionMenu {
        actions: Vec::new(),
        selected: 0,
        refactor: false,
    });
    app.preview_selected_code_action();
    app.code_actions = None;

    // 2. `lsp_file_ops`: empty replies and pending_file_op execution (Rename).
    app.on_will_file_ops_reply(&[], true);
    let old_p = dir.join("rename_old.txt");
    let new_p = dir.join("rename_new.txt");
    std::fs::write(&old_p, "hi").unwrap();
    app.hold_file_op(super::lsp_file_ops::FileOpCont::Rename {
        old: old_p,
        new: new_p.clone(),
    });
    app.on_will_file_ops_reply(&[], true);
    assert!(new_p.exists());
    app.announce_file_ops(&[]);

    // 3. `debug_panel`: unsupported actions when DAP is inactive.
    app.run_action("debug.data_breakpoint");
    app.run_action("debug.instruction_breakpoint");
    app.accept_set_variable("99");

    // 4. `ai`: inactive poller.
    app.poll_ai_replace();

    // 5. `helix` & `modal`: keymap-specific edge branches.
    app.editor.tabs.clear();
    app.editor.new_tab_with_content("    one two\nthree four\n");
    app.settings.keymap = "helix".into();
    app.on_key(kc('<'));
    app.on_key(kc('.'));
    app.settings.keymap = "vi".into();
    app.modal_mode = vix_modal::Mode::Normal;
    app.on_key(k(KeyCode::Left));
    app.on_key(k(KeyCode::Right));

    let _ = std::fs::remove_dir_all(&dir);
}

/// Wave K: `tui/src/app.rs` & `tui/src/ui/*` remaining testable branches.
#[test]
#[allow(clippy::too_many_lines, reason = "multi-scenario coverage test")]
fn wave_k_app_and_ui_edge_branches() {
    let dir = temp("wave-k");
    let mut app = app_at(&dir);
    app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);

    // 1. Save edit surfaces with no active tab open.
    app.editor.new_tab_with_content("a,b\n1,2\n");
    app.run_action("tools.edit_table");
    app.editor.tabs.clear();
    app.save_edit_table();
    app.edit = None;

    app.editor.new_tab_with_content("- a\n  - b\n");
    app.run_action("tools.edit_outline");
    app.editor.tabs.clear();
    app.save_edit_outline();
    app.edit = None;

    #[cfg(feature = "sql")]
    {
        app.editor.new_tab_with_content("SELECT 1;\n");
        app.run_action("tools.edit_sql");
        app.editor.tabs.clear();
        app.save_edit_sql();
        app.edit = None;
    }

    app.editor.new_tab_with_content("{\"k\": 1}\n");
    app.run_action("tools.edit_json");
    app.editor.tabs.clear();
    app.save_edit_value();
    app.edit = None;

    app.editor.new_tab_with_content("hi");
    app.run_action("tools.edit_bytes");
    app.editor.tabs.clear();
    app.save_edit_bytes();
    app.edit = None;

    // 2. HTML panel insert onto a read-only tab (insert_str returns false).
    app.editor.new_tab_with_content("hello");
    app.editor.active_tab_mut().unwrap().read_only = true;
    app.run_action("tools.html_entities");
    app.html_key(k(KeyCode::Enter));
    app.html_panel = None;

    // 3. Opening dashboard twice cancels the first background worker.
    app.run_action("view.dashboard");
    app.run_action("view.dashboard");
    app.dashboard = None;

    // 4. Pomodoro Esc while running stops and keeps phase transition clean.
    app.run_action("tools.pomodoro");
    app.pomodoro_primary(); // Idle -> Work
    app.pomodoro_key(k(KeyCode::Esc));

    // 5. `clear_marks`, `find_with`, `replace_range_chars` with no active tab.
    app.editor.tabs.clear();
    app.clear_marks();
    let re = regex::Regex::new("a").unwrap();
    assert_eq!(app.find_with(&re, true), (0, 0));
    app.replace_range_chars(0, 0, "x");

    // 6. `apply_replace_confirm` / `apply_wgrep_confirm` when review is missing.
    app.replace_confirm = Some(super::ReplaceConfirm {
        plan: Vec::new(),
        replaced: 0,
        lines: Vec::new(),
        scroll: 0,
    });
    app.replace_review = None;
    app.apply_replace_confirm();

    app.wgrep_confirm = Some(super::ReplaceConfirm {
        plan: Vec::new(),
        replaced: 0,
        lines: Vec::new(),
        scroll: 0,
    });
    app.wgrep_review = None;
    app.apply_wgrep_confirm();

    // 7. `search_mouse` Replace row click & interactive toggle skip.
    app.editor.new_tab_with_content("foo bar foo\n");
    app.run_action("edit.query_replace");
    let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 24)).unwrap();
    term.draw(|f| crate::ui::draw(&mut app, f)).unwrap();
    let r = app.layout.search;
    app.search_mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: r.x + 1,
        row: r.y + 2,
        modifiers: KeyModifiers::NONE,
    });
    let rc = app.layout.search_case;
    app.search_mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: rc.x,
        row: rc.y,
        modifiers: KeyModifiers::NONE,
    });
    app.end_search();

    // 8. Multi-tab inactive rendering + narrow status bar + minimap draw.
    app.editor.new_tab_with_content("second tab\nline 2\n");
    app.settings.viewport.show_minimap = true;
    let mut small = ratatui::Terminal::new(ratatui::backend::TestBackend::new(30, 10)).unwrap();
    small.draw(|f| crate::ui::draw(&mut app, f)).unwrap();

    // 9. Explorer: symlink, expanded dir, and cut-pending dimming (`ui/explorer.rs`).
    let sub = dir.join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    let target = sub.join("f.txt");
    std::fs::write(&target, "hi").unwrap();
    #[cfg(unix)]
    let _ = std::os::unix::fs::symlink(&target, dir.join("link.txt"));
    app.explorer.rebuild();
    if let Some(node) = app.explorer.nodes.iter_mut().find(|n| n.is_dir) {
        node.expanded = true;
    }
    app.clip.push(target);
    app.flags.insert(super::AppFlags::CLIP_CUT);
    app.visible.insert(super::Visible::EXPLORER);
    term.draw(|f| crate::ui::draw(&mut app, f)).unwrap();

    // 10. Menu bar mirrored RTL submenu + out-of-range menu index (`ui/menu_bar.rs`).
    app.settings.locale = "ar".into();
    app.menu.open = Some(999);
    term.draw(|f| crate::ui::draw(&mut app, f)).unwrap();
    // Find a menu with a submenu & subsubmenu and draw it in RTL.
    'outer: for (mi, m) in app.menu.defs().iter().enumerate() {
        for (ii, it) in m.items.iter().enumerate() {
            if let Some(subs) = it.submenu {
                for (si, sub_it) in subs.iter().enumerate() {
                    if sub_it.submenu.is_some() {
                        app.menu.open = Some(mi);
                        app.menu.item = Some(ii);
                        app.menu.sub = Some(si);
                        app.menu.subsub = Some(0);
                        term.draw(|f| crate::ui::draw(&mut app, f)).unwrap();
                        break 'outer;
                    }
                }
            }
        }
    }
    app.menu.close();
    app.settings.locale = "en".into();

    #[cfg(all(unix, feature = "dap"))]
    {
        // 11. Debug dock scroll clamping + watch header + empty row + focused selection (`ui/docks.rs`).
        let adapter = crate::dap::DebugAdapter::new("cat", vec!["rs".into()], vec!["cat".into()]);
        let started = app.dap.start(
            &adapter,
            "/a.rs",
            std::collections::HashMap::new(),
            crate::dap::StartMode::Launch,
        );
        assert!(started);
        app.dap_view
            .watches
            .push(("counter".to_string(), "42".to_string()));
        app.visible.insert(super::Visible::DEBUG_PANEL);
        app.focus = Focus::Debug;
        app.dap_view.selected = 0;
        app.dap_view.scroll = 3;
        small.draw(|f| crate::ui::draw(&mut app, f)).unwrap();
        app.dap_view.selected = 5;
        app.dap_view.scroll = 0;
        small.draw(|f| crate::ui::draw(&mut app, f)).unwrap();
        app.dap.stop();
    }

    let _ = std::fs::remove_dir_all(&dir);
}

/// Wave L1: keybinding rebind/reset errors, macro save errors, zoom fallback, theme fallback, `on_exit` settings error.
#[test]
fn wave_l_app_keybindings_macros_zoom_and_exit() {
    // It applies a custom theme and previews Dark in the live theme.
    let _theme = crate::test_scratch::live_theme_lock();
    let dir = temp("wave-l-kb");
    let mut app = app_at(&dir);

    // `accept_rebind_key_at`: None path, then unwritable directory path.
    app.pending_rebind_action_id = Some("file.save".into());
    app.accept_rebind_key_at("C-k", None);
    app.pending_rebind_action_id = Some("file.save".into());
    app.accept_rebind_key_at("C-k", Some(&dir));

    // `reset_selected_keybinding_at`: None path, then unwritable directory path.
    let row = vix_keybinding_editor_panel::Row {
        key_token: "C-k".into(),
        key_display: "Ctrl+K".into(),
        action_id: "file.save".into(),
        action_title: "Save".into(),
        source: vix_keybinding_editor_panel::Source::User,
    };
    app.keybinding_editor = Some(vix_keybinding_editor_panel::Panel::open(vec![row]));
    app.reset_selected_keybinding_at(None);
    app.reset_selected_keybinding_at(Some(&dir));
    app.keybinding_editor = None;
    app.keybinding_editor_key(k(KeyCode::Backspace));

    // `save_macro_at`: None path, then directory path fails write.
    app.macro_keys.push(kc('a'));
    app.save_macro_at("m1", None);
    app.save_macro_at("m1", Some(&dir));

    // `terminal_zoom_for` unsupported terminal.
    app.terminal_zoom_for("dumb", 1);
    assert_eq!(app.status, t!("status.zoom_unsupported").to_string());

    // `apply_saved_theme_from` fallback to `themes.first()` when neither value nor "dark" exists.
    let mut custom = App::available_custom_themes()
        .into_iter()
        .next()
        .expect("bundled theme");
    custom.name = "Solar".into();
    App::apply_saved_theme_from("nonexistent", &[custom]);
    crate::theme::set_custom(None);

    // `shortcut_rows` unknown keymap + `preview_menu_theme` already previewing.
    app.settings.keymap = "unknown-keymap".into();
    let _ = app.shortcut_rows();
    app.theme_preview = Some("Dark".into());
    app.preview_menu_theme("view.theme:Dark");
    app.theme_preview = None;

    // `on_exit` settings save failure when `settings_path` points at a directory.
    app.settings_path = Some(dir.clone());
    app.on_exit();
    assert!(
        app.messages
            .items
            .iter()
            .any(|m| m.level == crate::messages::Level::Warn)
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// Wave L2: overwrite mode multi-caret, comment banner default prefix, dashboard cancel/symlink, linked edit, test failure, LSP server down.
#[test]
fn wave_l_app_editor_dashboard_lsp_and_prompts() {
    let dir = temp("wave-l-ed");
    let mut app = app_at(&dir);
    app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);

    // `editor_key` in OVERWRITE mode with multi-caret -> `return false`.
    app.editor.new_tab_with_content("ab\ncd\n");
    app.flags.insert(super::AppFlags::OVERWRITE);
    app.editor
        .active_tab_mut()
        .expect("tab")
        .editor
        .add_caret_at(3);
    app.editor_key(kc('x'));
    app.flags.remove(super::AppFlags::OVERWRITE);

    // `comment_banner` wraps the active line in a banner using the language comment prefix.
    app.editor.new_tab_with_content("Title\n");
    app.comment_banner();
    assert!(app.editor.active_tab().expect("tab").text().contains("//"));

    // `maybe_complete_wiki_link` returns early when completion popup is open.
    app.completion = Some(super::completion::CompletionPopup::new(
        Vec::new(),
        false,
        0,
        "",
    ));
    app.maybe_complete_wiki_link();
    app.completion = None;

    // `open_dashboard` cancels a leftover cancel token + `dir_size`/`count_files` with symlink.
    let prev_cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    app.dashboard = None;
    app.dashboard_cancel = Some(std::sync::Arc::clone(&prev_cancel));
    let sub = dir.join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    let f = sub.join("f.txt");
    std::fs::write(&f, "hello").unwrap();
    #[cfg(unix)]
    let _ = std::os::unix::fs::symlink(&f, dir.join("sym"));
    let no_cancel = std::sync::atomic::AtomicBool::new(false);
    let _ = super::dir_size(&dir, &no_cancel);
    let _ = super::count_files(&dir, &no_cancel);
    app.open_dashboard();
    assert!(prev_cancel.load(std::sync::atomic::Ordering::Relaxed));
    app.close_dashboard();

    // `apply_linked_edit` with inverted range and with no active tab.
    app.editor.new_tab_with_content("abcdef");
    app.linked_ranges = Some(vec![(4, 2)]);
    app.apply_linked_edit("X");
    app.editor.tabs.clear();
    app.linked_ranges = Some(vec![(0, 1)]);
    app.apply_linked_edit("Y");

    // `finish_test_run` non-zero exit with zero parsed failures.
    app.test_buffer.clear();
    app.status.clear();
    app.finish_test_run(1);
    assert_ne!(
        app.status, "",
        "a failed run is reported even with no parsed failures"
    );

    // `handle_lsp_event` server crashed + `accept_prompt` empty OpenLargeFile / LspRename.
    app.handle_lsp_event(crate::lsp::LspEvent::ServerCrashed("rust-analyzer".into()));
    app.prompt = Some(super::Prompt::new(
        super::PromptKind::OpenLargeFile,
        "Open".to_string(),
    ));
    app.accept_prompt();
    app.prompt = Some(super::Prompt::new(
        super::PromptKind::LspRename,
        "Rename".to_string(),
    ));
    app.accept_prompt();

    // `replace_confirm_key` partial review with workspace_search = None + `contacts_action`.
    app.workspace_search = None;
    app.replace_review = Some(super::ReplaceReview::new(super::ReviewOrigin::Text, true));
    app.replace_confirm_key(kc('y'));
    assert!(app.contacts_action("org.contacts.link_complete"));

    // `decode_image` on corrupt data & directory.
    #[cfg(feature = "image")]
    {
        let bad = dir.join("bad.png");
        std::fs::write(&bad, b"not-an-image").unwrap();
        assert!(super::decode_image(&bad).is_err());
        assert!(super::decode_image(&dir).is_err());
    }

    let _ = std::fs::remove_dir_all(&dir);
}

/// Wave L3: remaining guard returns in `app.rs` (spell, search, unsaved, confirm, mouse, plan).
#[test]
fn wave_l_app_misc_guards_and_mouse() {
    let dir = temp("wave-l-misc");
    let mut app = app_at(&dir);
    app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);

    // No-tab guards for spellcheck, word highlight, nav, jump, editorconfig, editor_mouse, pane rect.
    app.editor.tabs.clear();
    app.flags.insert(super::AppFlags::SPELLCHECK);
    app.toggle_spellcheck();
    app.refresh_word_highlight();
    app.nav_back();
    app.nav_forward();
    app.open_jump();
    app.apply_editorconfig_indent(&dir.join("a.rs"));
    app.refresh_focused_pane_rect();
    app.poll_editor_drag();
    app.editor_mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 1,
        row: 1,
        modifiers: KeyModifiers::NONE,
    });

    // `search_key` with `vi_search_origin` and no tab, plus `Alt+Z` when `search` is None.
    app.vi_search_origin = Some(0);
    app.search_key(k(KeyCode::Enter));
    app.search = None;
    app.search_key(KeyEvent::new(KeyCode::Char('z'), KeyModifiers::ALT));

    // `search_mouse` clicking row 1 (non-field row) while replacing.
    app.editor.new_tab_with_content("foo\n");
    app.start_search(true);
    app.layout.search = ratatui::layout::Rect::new(0, 0, 40, 4);
    app.search_mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 2,
        row: 1,
        modifiers: KeyModifiers::NONE,
    });
    app.end_search();

    // `unsaved_discard` in Quit mode with no tabs + `advance_quit` with dirty tab and unsaved = None.
    app.editor.tabs.clear();
    app.unsaved = Some(super::UnsavedPrompt {
        mode: super::UnsavedMode::Quit,
        name: "x".into(),
    });
    app.unsaved_discard();
    app.editor.new_tab_with_content("dirty");
    app.editor.active_tab_mut().expect("tab").dirty = true;
    app.unsaved = None;
    app.advance_quit();

    // `confirm_key` OpenLarge with empty paths ('y' and 'v').
    for ch in ['y', 'v'] {
        app.confirm = Some(super::Confirm {
            kind: super::ConfirmKind::OpenLarge,
            paths: Vec::new(),
            message: String::new(),
        });
        app.confirm_key(kc(ch));
    }

    // `paste_key('o')` with empty queue + `plan_text_replace` with nonexistent `only` path.
    app.paste = Some(super::PasteOp {
        queue: std::collections::VecDeque::new(),
        target: dir.clone(),
        cut: false,
        overwrite_all: false,
        skip_all: false,
        conflict: None,
    });
    app.paste_key(kc('o'));

    let mut ws = crate::workspace_search::WorkspaceSearch::new(true);
    ws.query = "foo".into();
    ws.replace = "bar".into();
    app.workspace_search = Some(ws);
    let missing = dir.join("does-not-exist.txt");
    assert!(!app.plan_text_replace(Some(&[missing])));

    // `open_or_expand_selected` / `preview_selected` with empty explorer nodes.
    app.explorer.nodes.clear();
    app.open_or_expand_selected();
    app.preview_selected();

    let _ = std::fs::remove_dir_all(&dir);
}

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

use crate::app::info_panel::InfoSlot;
use crate::integration::common::*;

#[test]
fn snippet_picker_filters_and_inserts_bundled() {
    let mut app = app_at(Path::new("."));
    app.run_action("tools.snippets");
    assert!(app.snippets.is_some(), "Tools → Snippets opens the picker");
    // The library includes the bundled snippets.
    assert!(app.snippet_library.iter().any(|s| s.name == "TODO comment"));

    // Filter to the TODO snippet and insert it.
    for c in "todo".chars() {
        app.on_key(key(c));
    }
    app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(app.snippets.is_none(), "Enter inserts and closes");
    assert!(
        app.editor
            .active_tab()
            .unwrap()
            .text()
            .starts_with("TODO: ")
    );
}

#[test]
fn media_type_picker_filters_and_inserts() {
    let mut app = app_at(Path::new("."));
    app.run_action("tools.media_types");
    assert!(
        app.info.media_type_panel().is_some(),
        "Media Types opens the picker"
    );

    // Type to filter down to SVG, then Enter inserts the media type.
    for c in "svg".chars() {
        app.on_key(key(c));
    }
    app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(app.editor.active_tab().unwrap().text(), "image/svg+xml");

    // Esc closes it.
    app.on_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert!(app.info.media_type_panel().is_none());

    // The lookup table is also usable directly by extension.
    assert_eq!(
        vix::media_type::for_extension("png").unwrap().media_type,
        "image/png"
    );
}

#[test]
fn tools_draw_inserts_ditaa_ascii_art() {
    let mut app = app_at(Path::new("."));
    app.run_action("tools.draw.rectangle");
    let text = app.editor.active_tab().unwrap().text();
    assert!(text.contains("+-------+"), "rectangle: {text:?}");
    assert!(text.contains("|       |"));

    let mut app = app_at(Path::new("."));
    app.run_action("tools.draw.rounded");
    let text = app.editor.active_tab().unwrap().text();
    assert!(
        text.contains("/-------\\") && text.contains("\\-------/"),
        "rounded: {text:?}"
    );

    let mut app = app_at(Path::new("."));
    app.run_action("tools.draw.arrow_right");
    assert_eq!(app.editor.active_tab().unwrap().text(), "------->");
}

#[test]
fn roam_capture_insert_dailies_and_views() {
    let dir = unique_dir("roam");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let mut app = app_at(&dir);

    // Capture a node: the prompt creates an .org file and opens it.
    app.run_action("roam.capture");
    assert!(app.prompt.is_some(), "Roam → Capture opens a prompt");
    type_str(&mut app, "My First Note");
    app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    let node = app.editor.active_tab().unwrap().text();
    assert!(
        node.contains("#+title: My First Note"),
        "node has title: {node:?}"
    );
    assert!(node.contains(":ID:"), "node has an ID drawer");
    assert!(
        dir.join("my-first-note.org").exists(),
        "node file written to disk"
    );

    // Insert a link to a (new) node into the current buffer without leaving it.
    let mut app = app_at(&dir);
    app.run_action("roam.node_insert");
    type_str(&mut app, "Another Note");
    app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    let buf = app.editor.active_tab().unwrap().text();
    assert!(
        buf.contains("[[id:") && buf.contains("][Another Note]]"),
        "link inserted: {buf:?}"
    );

    // Dailies → Today creates and opens today's daily note under daily/.
    app.run_action("roam.dailies_today");
    let daily = app.editor.active_tab().unwrap().text();
    assert!(
        daily.starts_with(":PROPERTIES:") && daily.contains("#+title: 20"),
        "daily note: {daily:?}"
    );

    // Graph and Sync compile cross-node buffers.
    app.run_action("roam.graph");
    assert!(
        app.editor
            .active_tab()
            .unwrap()
            .text()
            .contains("flowchart LR")
    );
    app.run_action("roam.db_sync");
    assert!(
        app.editor
            .active_tab()
            .unwrap()
            .text()
            .contains("Roam Nodes")
    );

    // Add a tag to the active node buffer.
    let mut app = app_at(&dir);
    type_str(&mut app, "#+title: Tagged\n");
    app.run_action("roam.tag_add");
    type_str(&mut app, "work");
    app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(
        app.editor
            .active_tab()
            .unwrap()
            .text()
            .contains("#+filetags: :work:")
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn roam_node_insert_and_transclusion_recreate_a_missing_root() {
    // T518 (Run H): `roam_insert_link` and `node_insert_transclusion` shared
    // an identical "find or create the node" preamble, but a copy-paste drift
    // left one of the two copies without `create_dir_all` — so creating a
    // brand-new node silently failed whenever `self.root` itself didn't exist
    // on disk (the file's parent directory). Both are now backed by one
    // shared helper (`App::roam_find_or_create_node`) that always creates it;
    // this proves neither call site regressed and the bug can't recur on
    // just one of the two paths again.
    let dir = unique_dir("roam-missing-root");
    let mut app = app_at(&dir);
    fs::remove_dir_all(&dir).unwrap(); // root now missing on disk

    app.run_action("roam.node_insert");
    type_str(&mut app, "Recreated Root");
    app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(
        dir.join("recreated-root.org").exists(),
        "roam.node_insert recreates the missing root and writes the node"
    );
    let buf = app.editor.active_tab().unwrap().text();
    assert!(
        buf.contains("[[id:") && buf.contains("][Recreated Root]]"),
        "link inserted despite the missing root: {buf:?}"
    );

    fs::remove_dir_all(&dir).unwrap(); // root missing again for the second call

    let mut app = app_at(&dir);
    type_str(&mut app, "#+title: Host\n");
    app.run_action("node.insert_transclusion");
    type_str(&mut app, "Also Recreated");
    app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(
        dir.join("also-recreated.org").exists(),
        "node.insert_transclusion recreates the missing root and writes the node"
    );
    let buf = app.editor.active_tab().unwrap().text();
    assert!(
        buf.contains("#+transclude:"),
        "transclusion directive inserted despite the missing root: {buf:?}"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn matching_tag_jumps_between_open_and_close() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "<div><span>x</span></div>");
    // Move to the start (into the opening <div>) and jump to its </div>.
    app.on_key(keycode(KeyCode::Home));
    app.on_key(keycode(KeyCode::Right)); // inside <div>
    app.run_action("nav.matching_tag");
    let col = app.editor.cursor_1based().1;
    assert_eq!(col, 20, "jumped to the </div> at col 20 (1-based)");
}

#[test]
fn comment_banner_boxes_the_current_line() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "Section Title");
    app.run_action("edit.comment_banner");
    let text = app.editor.active_tab().unwrap().text();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 3, "three banner lines: {text:?}");
    assert!(lines[0].contains('='), "top rule: {:?}", lines[0]);
    assert!(
        lines[1].contains("Section Title"),
        "title line: {:?}",
        lines[1]
    );
    assert!(lines[2].contains('='), "bottom rule: {:?}", lines[2]);
}

#[test]
fn goto_percent_and_byte_move_the_cursor() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "l1\nl2\nl3\nl4\nl5\n"); // 6 lines (incl. trailing)
    // 50% of the way through jumps roughly to the middle.
    app.run_action("nav.goto_percent");
    for c in "50".chars() {
        app.on_key(key(c));
    }
    app.on_key(keycode(KeyCode::Enter));
    let mid = app.editor.cursor_1based().0;
    assert!((2..=4).contains(&mid), "50% lands mid-file, got line {mid}");

    // Go to byte 0 returns to the start.
    app.run_action("nav.goto_byte");
    app.on_key(key('0'));
    app.on_key(keycode(KeyCode::Enter));
    assert_eq!(
        app.editor.cursor_1based(),
        (1, 1),
        "byte 0 is the file start"
    );
}

#[test]
fn read_only_blocks_edits_but_allows_navigation() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "locked");
    app.run_action("view.read_only");
    // Typing is blocked.
    type_str(&mut app, "XYZ");
    assert_eq!(
        app.editor.active_tab().unwrap().text(),
        "locked",
        "typing blocked"
    );
    // A destructive command is blocked.
    app.run_action("edit.reverse_lines");
    assert_eq!(
        app.editor.active_tab().unwrap().text(),
        "locked",
        "command blocked"
    );
    // Toggling it back off restores editing.
    app.run_action("view.read_only");
    type_str(&mut app, "!");
    let txt = app.editor.active_tab().unwrap().text();
    assert!(txt.ends_with('!'), "editing restored: {txt:?}");
}

#[test]
fn text_transforms_squeeze_eol_and_rot13() {
    // Squeeze blank lines over the whole buffer (no selection).
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "a\n\n\n\nb\n");
    app.run_action("edit.squeeze_blank_lines");
    assert_eq!(app.editor.active_tab().unwrap().text(), "a\n\nb\n");

    // ROT13 over a selection.
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "Hello");
    app.on_key(ctrl('a'));
    app.run_action("tools.convert.rot13");
    assert_eq!(app.editor.active_tab().unwrap().text(), "Uryyb");

    // Convert to CRLF.
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "x\ny\n");
    app.run_action("edit.eol_crlf");
    assert_eq!(app.editor.active_tab().unwrap().text(), "x\r\ny\r\n");
}

#[test]
fn which_key_lists_candidates_after_a_leader() {
    let mut app = app_at(Path::new("."));
    app.settings.keymap = "spacemacs".to_string();
    // No prefix pending → no which-key.
    assert!(app.which_key().is_none());
    // Press the Space leader, then 'f' → candidates like "ff", "fr", "fs", "fp".
    app.on_key(key(' '));
    app.on_key(key('f'));
    let (title, rows) = app.which_key().expect("which-key active after SPC f");
    assert!(
        title.contains('f'),
        "title shows the pending sequence: {title:?}"
    );
    assert!(
        rows.iter().any(|(k, a)| k == "f" && a == "file.open"),
        "SPC f f = open: {rows:?}"
    );
    assert!(
        rows.iter().any(|(_, a)| a == "file.save"),
        "includes SPC f s save"
    );
}

#[test]
fn clipboard_history_records_copies_and_pastes_from_it() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "alpha beta");
    // Select "alpha" (first 5 chars) and copy it.
    app.on_key(keycode(KeyCode::Home));
    for _ in 0..5 {
        app.on_key(KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT));
    }
    app.run_action("edit.copy");
    assert!(
        app.clipboard_ring.iter().any(|e| e == "alpha"),
        "copy recorded: {:?}",
        app.clipboard_ring
    );
    // Collapse the selection, then move to end of buffer to paste there.
    app.on_key(keycode(KeyCode::Right));
    app.on_key(keycode(KeyCode::End));
    app.run_action("edit.paste_from_history");
    draw_frame(&mut app, 120, 40);
    draw_frame(&mut app, 50, 16);
    assert!(app.chooser.clipboard().is_some(), "history picker opens");
    app.on_key(keycode(KeyCode::Enter));
    assert!(
        app.editor
            .active_tab()
            .unwrap()
            .text()
            .contains("betaalpha"),
        "pasted from history"
    );
}

#[test]
#[cfg(feature = "http")]
fn http_send_reports_when_buffer_has_no_request() {
    // A buffer without a request line is rejected up front (no network attempt).
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "just some prose\n");
    app.run_action("tools.http_send");
    assert!(app.status.to_lowercase().contains("http") || app.status.contains("METHOD"));
    assert!(!app.http_running(), "no request was dispatched");
}

#[test]
#[cfg(feature = "http")]
fn http_send_refuses_an_unresolved_variable_without_dispatching() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "GET https://example.invalid/{{nope}}\n");
    app.run_action("tools.http_send");
    assert!(!app.http_running(), "an unresolved variable must not send");
    // A chained reference to a request that was never sent is refused too.
    let mut app = app_at(Path::new("."));
    type_str(
        &mut app,
        "GET https://example.invalid/{{login.response.body.$.token}}\n",
    );
    app.run_action("tools.http_send");
    assert!(!app.http_running());
}

#[test]
#[cfg(feature = "http")]
fn http_copy_curl_works_on_the_block_at_the_cursor() {
    let mut app = app_at(Path::new("."));
    type_str(
        &mut app,
        "@h = https://example.invalid\n###\nGET {{h}}/a\n###\nGET {{h}}/b\n",
    );
    app.run_action("tools.http_copy_curl");
    assert!(app.status.contains("curl"), "status: {}", app.status);
    assert!(!app.http_running(), "copying never sends");
}

#[test]
#[cfg(feature = "http")]
fn http_environment_chooser_picks_and_remembers_the_active_environment() {
    let dir =
        vix_fileops::user_dirs::temp_dir().join(format!("vix-http-env-{}", std::process::id()));
    std::fs::create_dir_all(dir.join(".vix")).unwrap();
    std::fs::write(
        dir.join(".vix/http-env.json"),
        r#"{"$shared": {"v": "1"}, "dev": {"h": "https://example.invalid"}}"#,
    )
    .unwrap();
    let mut app = app_at(&dir);
    type_str(&mut app, "GET {{h}}/a\n");
    // No environment active: `{{h}}` is unknown, so nothing is copied.
    app.run_action("tools.http_copy_curl");
    assert!(!app.status.contains("curl"), "status: {}", app.status);
    // Choose `dev` (row 0 is "no environment").
    app.run_action("tools.http_environment");
    draw_frame(&mut app, 120, 40);
    draw_frame(&mut app, 50, 16);
    assert!(app.chooser.http_env().is_some());
    app.on_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
    app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(app.chooser.http_env().is_none());
    assert_eq!(
        std::fs::read_to_string(dir.join(".vix/http-env.active")).unwrap(),
        "dev"
    );
    app.run_action("tools.http_copy_curl");
    assert!(app.status.contains("curl"), "status: {}", app.status);
    // Without an environments file the chooser says so instead of opening.
    std::fs::remove_file(dir.join(".vix/http-env.json")).unwrap();
    app.run_action("tools.http_environment");
    assert!(app.chooser.http_env().is_none());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn jump_to_line_labels_move_the_cursor() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "line0\nline1\nline2\nline3\n");
    // Enter jump mode: line N gets label = Nth letter (a, b, c, …).
    app.run_action("nav.jump");
    assert!(app.jump.is_some(), "jump mode active");
    // 'c' is the 3rd label → 0-based line 2.
    app.on_key(key('c'));
    assert!(app.jump.is_none(), "jump mode exits on match");
    assert_eq!(
        app.editor.cursor_1based().0,
        3,
        "cursor on line 3 (0-based 2)"
    );
}

#[test]
fn scratch_buffer_opens_unsaved_with_a_header() {
    let mut app = app_at(Path::new("."));
    let before = app.editor.tabs.len();
    app.run_action("file.scratch");
    assert_eq!(app.editor.tabs.len(), before + 1);
    let tab = app.editor.active_tab().unwrap();
    assert!(tab.path.is_none(), "scratch buffer is not file-backed");
    assert!(tab.text().contains("Scratch buffer"), "has the header");
}

#[test]
fn align_on_equals_pads_the_selection() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "a = 1\nbbb = 2\n");
    app.on_key(ctrl('a')); // select all
    app.run_action("edit.align.equals");
    assert_eq!(
        app.editor.active_tab().unwrap().text(),
        "a   = 1\nbbb = 2\n"
    );
}

#[test]
fn surround_wraps_and_unwraps_the_selection() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "word");
    app.on_key(ctrl('a')); // select all
    app.run_action("edit.surround.paren");
    assert_eq!(app.editor.active_tab().unwrap().text(), "(word)");
    // Repeating the same surround removes it (toggle_wrap behavior).
    app.on_key(ctrl('a'));
    app.run_action("edit.surround.paren");
    assert_eq!(app.editor.active_tab().unwrap().text(), "word");
}

/// The active tab's text.
fn surround_text(app: &App) -> String {
    app.editor.active_tab().unwrap().text()
}

#[test]
fn surround_wraps_every_selection_on_one_line_and_across_lines() {
    // T943: three selections, two on the first line and one on the next.
    let mut app = app_at(Path::new("."));
    buffer_with(&mut app, "ab ab\nab\n", 1);
    app.run_action("edit.select_all_occurrences");
    app.run_action("edit.surround.paren");
    assert_eq!(surround_text(&app), "(ab) (ab)\n(ab)\n");
    // Each caret ends after its own wrapped text, shifted by the pairs
    // inserted before it on the same line and on earlier lines.
    let mut carets = app.editor.active_tab().unwrap().editor.caret_positions();
    carets.sort_unstable();
    assert_eq!(carets, vec![4, 9, 14]);
    // One undo step takes back every wrap.
    app.run_action("edit.undo");
    assert_eq!(surround_text(&app), "ab ab\nab\n");
}

#[test]
fn surround_unwraps_every_selection_and_pairs_every_bare_caret() {
    // Unwrap: each line is its own selection, each already quoted.
    let mut app = app_at(Path::new("."));
    buffer_with(&mut app, "\"a\"\n\"b\"\n", 0);
    app.run_action("edit.select_all");
    app.run_action("edit.split_selection_into_lines");
    app.run_action("edit.surround.double_quote");
    assert_eq!(surround_text(&app), "a\nb\n");
    // Bare carets: an empty pair at each, the caret between the halves, so
    // typing fills every pair.
    let mut app = app_at(Path::new("."));
    buffer_with(&mut app, "x\ny\n", 1);
    app.run_action("spawn_multi_cursor_down");
    app.run_action("edit.surround.bracket");
    assert_eq!(surround_text(&app), "x[]\ny[]\n");
    type_str(&mut app, "1");
    assert_eq!(surround_text(&app), "x[1]\ny[1]\n");
}

#[test]
fn inline_markers_share_surround_and_wrap_every_selection() {
    // Tools → Insert → Marker and Org emphasis go through the same wrap.
    let mut app = app_at(Path::new("."));
    buffer_with(&mut app, "go go\n", 0);
    app.run_action("edit.select_all_occurrences");
    app.run_action("tools.insert.marker.bold");
    assert_eq!(surround_text(&app), "*go* *go*\n");
}

#[test]
fn pomodoro_start_closes_dialog_and_runs_in_background() {
    let mut app = app_at(Path::new("."));
    app.run_action("tools.pomodoro");
    assert!(
        app.visible.contains(vix::app::Visible::POMODORO),
        "dialog visible"
    );
    assert_eq!(app.pomodoro.as_ref().unwrap().label(), "25:00");
    assert!(!app.pomodoro_running());
    app.on_key(keycode(KeyCode::Down)); // 24 minutes
    app.on_key(keycode(KeyCode::Enter)); // Start
    // Start hides the dialog but the countdown keeps running.
    assert!(
        !app.visible.contains(vix::app::Visible::POMODORO),
        "dialog closed on Start"
    );
    assert!(app.pomodoro_running(), "timer still running in background");
    assert_eq!(app.pomodoro.as_ref().unwrap().label(), "24:00");
    // Reopening reveals the still-running timer.
    app.run_action("tools.pomodoro");
    assert!(app.visible.contains(vix::app::Visible::POMODORO));
    app.on_key(keycode(KeyCode::Enter)); // Stop → back to idle, dialog stays open
    assert!(!app.pomodoro_running(), "timer stopped");
    assert!(app.visible.contains(vix::app::Visible::POMODORO));
    app.on_key(keycode(KeyCode::Esc)); // close
    assert!(
        !app.visible.contains(vix::app::Visible::POMODORO) && app.pomodoro.is_none(),
        "dialog closed and timer dropped"
    );
}

#[test]
fn calculator_runs_and_inserts_result() {
    let mut app = app_at(Path::new("."));
    app.run_action("tools.calculator");
    assert!(app.calculator.is_some(), "dialog opened");
    for ch in "6*7".chars() {
        app.on_key(key(ch));
    }
    app.on_key(keycode(KeyCode::Enter)); // Run (input focused)
    assert_eq!(app.calculator.as_ref().unwrap().result(), Some("42"));
    app.on_key(keycode(KeyCode::Tab)); // focus Run
    app.on_key(keycode(KeyCode::Tab)); // focus Insert
    app.on_key(keycode(KeyCode::Enter)); // insert
    assert!(app.calculator.is_none(), "dialog closed after insert");
    assert_eq!(app.editor.active_tab().unwrap().text(), "42");
}

#[test]
fn unit_converter_inserts_converted_value() {
    let mut app = app_at(Path::new("."));
    app.run_action("tools.convert.unit");
    assert!(app.unit_converter.is_some(), "dialog opened");
    // Default is 1 m → km; the output is "0.001 km".
    app.on_key(keycode(KeyCode::Enter));
    assert!(app.unit_converter.is_none(), "dialog closed after insert");
    assert_eq!(app.editor.active_tab().unwrap().text(), "0.001 km");
}

#[test]
fn color_converter_syncs_fields_and_inserts() {
    let mut app = app_at(Path::new("."));
    app.run_action("tools.color_converter");
    assert!(app.color_converter.is_some(), "dialog opened");
    for ch in "#ff0000".chars() {
        app.on_key(key(ch));
    }
    {
        let conv = app.color_converter.as_ref().unwrap();
        assert_eq!(conv.fields[1], "rgb(255, 0, 0)", "RGB field synced");
        assert_eq!(conv.fields[2], "hsl(0, 100%, 50%)", "HSL field synced");
    }
    app.on_key(keycode(KeyCode::Enter)); // insert the focused (HEX) value
    assert!(app.color_converter.is_none(), "dialog closed after insert");
    assert_eq!(app.editor.active_tab().unwrap().text(), "#ff0000");
}

#[test]
fn convert_base64_round_trips_via_actions() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "hello");
    app.run_action("tools.convert.base64.encode");
    assert_eq!(app.editor.active_tab().unwrap().text(), "aGVsbG8=");
    app.run_action("tools.convert.base64.decode");
    assert_eq!(app.editor.active_tab().unwrap().text(), "hello");
}

#[test]
fn format_json_pretty_and_minify() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "{\"a\":1,\"b\":2}");
    app.run_action("tools.format.json_pretty");
    assert!(
        app.editor
            .active_tab()
            .unwrap()
            .text()
            .contains("\n  \"a\": 1")
    );
    app.run_action("tools.format.json_minify");
    assert_eq!(app.editor.active_tab().unwrap().text(), "{\"a\":1,\"b\":2}");
}

#[test]
fn convert_markdown_to_html_action_transforms_buffer() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "# Title");
    app.run_action("tools.convert.markdown.html");
    assert_eq!(app.editor.active_tab().unwrap().text(), "<h1>Title</h1>\n");
}

#[test]
fn convert_number_base_actions() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "255");
    app.run_action("tools.convert.number.hex");
    assert_eq!(app.editor.active_tab().unwrap().text(), "0xff");
    app.run_action("tools.convert.number.dec");
    assert_eq!(app.editor.active_tab().unwrap().text(), "255");
}

#[test]
fn convert_jwt_decode_action() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJhYmMifQ.sig");
    app.run_action("tools.convert.jwt");
    let text = app.editor.active_tab().unwrap().text();
    assert!(text.contains("\"alg\": \"HS256\""), "got: {text}");
    assert!(text.contains("\"sub\": \"abc\""), "got: {text}");
}

#[test]
fn convert_toml_to_json_action_transforms_buffer() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "name = \"Vix\"\n");
    app.run_action("tools.convert.toml.json");
    let text = app.editor.active_tab().unwrap().text();
    assert!(text.contains("\"name\": \"Vix\""), "got: {text}");
}

#[test]
fn convert_csv_to_json_action_transforms_buffer() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "a,b\n1,2\n");
    app.run_action("tools.convert.csv.json");
    let text = app.editor.active_tab().unwrap().text();
    assert!(text.contains("\"a\": \"1\""), "got: {text}");
}

#[test]
fn convert_failure_leaves_buffer_unchanged() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "not json");
    app.run_action("tools.convert.json.csv");
    // Invalid JSON: the buffer is left intact.
    assert_eq!(app.editor.active_tab().unwrap().text(), "not json");
}

#[test]
fn snippets_picker_inserts_selected_body() {
    let mut app = app_at(Path::new("."));
    app.run_action("tools.snippets");
    assert!(app.snippets.is_some(), "picker opened");
    app.on_key(keycode(KeyCode::Enter)); // insert the first snippet
    assert!(app.snippets.is_none(), "picker closed after insert");
    let text = app.editor.active_tab().unwrap().text();
    assert!(text.starts_with("#!/usr/bin/env bash"), "got: {text:?}");
}

#[test]
fn markdown_preview_renders_active_buffer() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "# Title\n\n- a\n- b\n");
    app.run_action("tools.markdown_preview");
    let p = app.markdown_preview.as_ref().expect("preview open");
    assert_eq!(p.lines[0], "Title");
    assert!(p.lines.iter().any(|l| l == "• a"), "{:?}", p.lines);
    app.on_key(keycode(KeyCode::Esc));
    assert!(app.markdown_preview.is_none(), "Esc closes the preview");
}

#[test]
fn markdown_preview_opens_scrolled_to_the_cursors_line() {
    let mut app = app_at(Path::new("."));
    let text = "# Title\n\npara one\n\npara two\n\npara three\n";
    let cursor = text.find("para two").unwrap();
    buffer_with(&mut app, text, cursor);

    app.run_action("tools.markdown_preview");

    let p = app.markdown_preview.as_ref().expect("preview open");
    assert_eq!(
        p.lines[p.scroll], "para two",
        "opens scrolled to the cursor's paragraph: {:?}",
        p.lines
    );
}

#[test]
fn markdown_toc_lists_headings_and_jumps_the_preview() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "# Title\n\nintro\n\n## Section\n\nbody\n");
    app.run_action("tools.markdown_preview");

    app.on_key(key('t'));
    assert!(app.markdown_toc.is_some(), "t opens the table of contents");
    let toc = app.markdown_toc.as_ref().unwrap();
    assert_eq!(toc.entries.len(), 2);
    assert_eq!(toc.entries[0].name, "Title");
    assert_eq!(toc.entries[1].name, "Section");

    app.on_key(keycode(KeyCode::Down)); // highlight "Section"
    app.on_key(keycode(KeyCode::Enter));

    assert!(
        app.markdown_toc.is_none(),
        "Enter closes the TOC, back to the preview"
    );
    assert!(
        app.markdown_preview.is_some(),
        "the preview itself stays open"
    );
    let p = app.markdown_preview.as_ref().unwrap();
    assert_eq!(p.lines[p.scroll], "Section", "scrolled to the heading");
}

#[test]
fn markdown_toc_esc_closes_only_the_toc_not_the_preview() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "# Title\n\nbody\n");
    app.run_action("tools.markdown_preview");
    app.on_key(key('t'));
    assert!(app.markdown_toc.is_some());

    app.on_key(keycode(KeyCode::Esc));

    assert!(app.markdown_toc.is_none(), "Esc closes the TOC");
    assert!(
        app.markdown_preview.is_some(),
        "the preview stays open underneath"
    );
}

#[test]
fn markdown_toc_with_no_headings_is_a_no_op() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "just a paragraph, no headings\n");
    app.run_action("tools.markdown_preview");
    app.status.clear();

    app.on_key(key('t'));

    assert!(app.markdown_toc.is_none());
    assert!(!app.status.is_empty(), "reports there are no headings");
}

#[test]
fn text_information_reports_counts() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "Hello world.\nHow are you?");
    app.run_action("tools.text_info");
    let p = app.info.text_info().expect("panel open");
    assert_eq!(p.rows[0].label, "Characters");
    assert_eq!(p.rows[0].value, "25");
    assert_eq!(p.rows[1].value, "5"); // words
    assert_eq!(p.rows[3].value, "2"); // sentences
    app.on_key(keycode(KeyCode::Enter)); // insert Characters value (25)
    assert!(app.editor.active_tab().unwrap().text().contains("25"));
}

#[test]
fn checksum_sha256_hashes_whole_buffer_when_unselected() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "abc");
    app.run_action("tools.checksum.sha256");
    assert_eq!(
        app.editor.active_tab().unwrap().text(),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn checksum_on_long_buffer_keeps_caret_in_range() {
    // Regression: a transform that shrinks the buffer (120 chars → 64-char hash)
    // must move the caret back in range, or the next render panics in char_to_line.
    use ratatui::{Terminal, backend::TestBackend};
    let mut app = app_at(Path::new("."));
    type_str(&mut app, &"x".repeat(120));
    app.run_action("tools.checksum.sha256");
    assert_eq!(app.editor.active_tab().unwrap().text().len(), 64);
    let mut term = Terminal::new(TestBackend::new(100, 30)).unwrap();
    term.draw(|f| vix::ui::draw(&mut app, f)).unwrap(); // must not panic
}

#[test]
fn generate_uuid_v4_inserts_a_canonical_uuid() {
    let mut app = app_at(Path::new("."));
    app.run_action("tools.insert.uuid.v4");
    let text = app.editor.active_tab().unwrap().text();
    assert_eq!(text.len(), 36, "v4 UUID is 36 chars: {text:?}");
    assert_eq!(text.chars().nth(14), Some('4'), "version digit is 4");
}

#[test]
fn generate_zid_sizes_insert_hex_of_the_right_length() {
    let mut app = app_at(Path::new("."));
    app.run_action("tools.insert.zid.128");
    let text = app.editor.active_tab().unwrap().text();
    assert_eq!(text.len(), 32, "128-bit ZID is 32 hex chars: {text:?}");
    assert!(
        text.chars()
            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
    );

    let mut app = app_at(Path::new("."));
    app.run_action("tools.insert.zid.512");
    assert_eq!(
        app.editor.active_tab().unwrap().text().len(),
        128,
        "512-bit ZID is 128 hex chars"
    );
}

#[test]
fn insert_markdown_snippets_insert_templates() {
    let mut app = app_at(Path::new("."));
    app.run_action("tools.insert.markdown.headline1");
    assert_eq!(app.editor.active_tab().unwrap().lines()[0], "# Headline 1");

    let mut app = app_at(Path::new("."));
    app.run_action("tools.insert.markdown.link");
    assert!(
        app.editor
            .active_tab()
            .unwrap()
            .text()
            .contains("[Example](https://www.example.com)"),
        "link snippet inserted"
    );

    let mut app = app_at(Path::new("."));
    app.run_action("tools.insert.markdown.table");
    assert!(
        app.editor
            .active_tab()
            .unwrap()
            .text()
            .contains("|---|---|---|"),
        "table snippet inserted"
    );
}

#[test]
fn insert_html_snippets_insert_templates() {
    let mut app = app_at(Path::new("."));
    app.run_action("tools.insert.html.headline1");
    assert_eq!(
        app.editor.active_tab().unwrap().lines()[0],
        "<h1>Headline</h1>"
    );

    let mut app = app_at(Path::new("."));
    app.run_action("tools.insert.html.link");
    assert!(
        app.editor
            .active_tab()
            .unwrap()
            .text()
            .contains("<a href=\"https://www.example.com\">Example</a>"),
        "link snippet inserted"
    );

    let mut app = app_at(Path::new("."));
    app.run_action("tools.insert.html.table");
    let text = app.editor.active_tab().unwrap().text();
    assert!(
        text.contains("<table>") && text.contains("<th>x</th>"),
        "table snippet inserted"
    );
}

#[test]
fn select_all_action_selects_whole_buffer() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "hello");
    app.run_action("edit.select_all"); // the menu / palette path
    app.on_key(key('z'));
    assert_eq!(app.editor.active_tab().unwrap().text(), "z");
}

#[test]
fn duplicate_line_copies_the_current_line() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "abc");
    // Ctrl+Shift+D duplicates the cursor line (Ctrl+D now adds a caret).
    app.on_key(KeyEvent::new(
        KeyCode::Char('D'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    ));
    assert_eq!(app.editor.active_tab().unwrap().lines(), vec!["abc", "abc"]);
}

#[test]
fn join_lines_merges_current_line_with_next() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "foo\nbar\nbaz");
    app.run_action("edit.go_first"); // cursor to the first line
    app.run_action("edit.join_lines");
    assert_eq!(
        app.editor.active_tab().unwrap().lines(),
        vec!["foo bar", "baz"]
    );
}

#[test]
fn sort_lines_orders_whole_buffer() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "banana\napple\ncherry");
    app.run_action("edit.sort_lines");
    assert_eq!(
        app.editor.active_tab().unwrap().lines(),
        vec!["apple", "banana", "cherry"]
    );
}

#[test]
fn line_transforms_via_actions() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "b\na\nb\na\n");
    app.run_action("edit.sort_unique");
    assert_eq!(app.editor.active_tab().unwrap().lines(), vec!["a", "b"]);

    let mut app = app_at(Path::new("."));
    type_str(&mut app, "one\ntwo\nthree");
    app.run_action("edit.reverse_lines");
    assert_eq!(
        app.editor.active_tab().unwrap().lines(),
        vec!["three", "two", "one"]
    );

    let mut app = app_at(Path::new("."));
    type_str(&mut app, "x\ny\nx");
    app.run_action("edit.remove_duplicate_lines");
    assert_eq!(app.editor.active_tab().unwrap().lines(), vec!["x", "y"]);

    let mut app = app_at(Path::new("."));
    type_str(&mut app, "foo   ");
    app.run_action("edit.trim_trailing_whitespace");
    assert_eq!(app.editor.active_tab().unwrap().text(), "foo");
}

#[test]
#[cfg(feature = "git")]
fn conflict_resolve_keeps_chosen_side() {
    let mut app = app_at(Path::new("."));
    type_str(
        &mut app,
        "a\n<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> b\nz\n",
    );
    app.run_action("edit.go_first"); // cursor to line 0
    app.run_action("git.conflict_ours");
    assert_eq!(app.editor.active_tab().unwrap().text(), "a\nours\nz\n");
}

#[test]
fn mode_and_suspend_actions() {
    let mut app = app_at(Path::new("."));
    app.run_action("command_mode");
    assert!(
        app.palette.is_some(),
        "command_mode opens the command palette"
    );
    let mut app = app_at(Path::new("."));
    app.run_action("shell_mode");
    assert!(
        app.prompt.is_some(),
        "shell_mode opens the run-command prompt"
    );
    let mut app = app_at(Path::new("."));
    app.run_action("suspend");
    assert!(
        app.flags.contains(AppFlags::SUSPEND_REQUESTED),
        "suspend flags the main loop"
    );
}

#[test]
fn inlay_hints_render_inline() {
    use ratatui::{Terminal, backend::TestBackend};
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "let x = 1;\n");
    // A ": i32" hint just after `x` (char column 5).
    app.editor
        .active_tab_mut()
        .unwrap()
        .editor
        .set_inlay_hints(vec![(0, 5, ": i32".to_string())]);
    let mut term = Terminal::new(TestBackend::new(80, 6)).unwrap();
    term.draw(|f| vix::ui::draw(&mut app, f)).unwrap();
    let screen: String = term
        .backend()
        .buffer()
        .content()
        .iter()
        .map(ratatui::buffer::Cell::symbol)
        .collect();
    assert!(screen.contains(": i32"), "inlay hint text is rendered");
    assert!(screen.contains("let x"), "real text still present");
}

#[test]
fn folding_hides_lines_and_renders() {
    use ratatui::{Terminal, backend::TestBackend};
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "fn a() {\n  x;\n  y;\n}\nfn b() {}\n");
    // Mark lines 0..=3 as a foldable range (normally supplied by the server).
    app.editor
        .active_tab_mut()
        .unwrap()
        .editor
        .set_fold_ranges(vec![(0, 3)]);
    app.run_action("edit.go_first"); // cursor to line 0
    app.run_action("editor.fold_toggle");
    let ed = &app.editor.active_tab().unwrap().editor;
    assert!(ed.has_folds(), "fold active");
    assert!(
        ed.is_line_hidden(1) && ed.is_line_hidden(3),
        "inner lines hidden"
    );
    assert!(!ed.is_line_hidden(0), "fold start stays visible");
    assert!(!ed.is_line_hidden(4), "line after fold visible");
    // Rendering with a fold active must not panic.
    let mut term = Terminal::new(TestBackend::new(80, 20)).unwrap();
    term.draw(|f| vix::ui::draw(&mut app, f)).unwrap();
    app.run_action("editor.unfold_all");
    assert!(!app.editor.active_tab().unwrap().editor.has_folds());
}

#[test]
fn bookmarks_toggle_and_list() {
    let dir = unique_dir("bookmarks");
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.txt");
    fs::write(&file, "one\ntwo\nthree\n").unwrap();
    let mut app = app_at(&dir);
    app.open_initial(&file);
    app.run_action("bookmark.toggle");
    assert_eq!(app.bookmarks.len(), 1, "bookmark added");
    app.run_action("bookmark.list");
    assert!(app.chooser.location().is_some(), "bookmark list opened");
    app.on_key(esc());
    app.run_action("bookmark.toggle"); // same line → removes
    assert!(app.bookmarks.is_empty(), "bookmark removed");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn autocomplete_completes_a_buffer_word() {
    let mut app = app_at(Path::new("."));
    // A long word exists earlier; typing its prefix then autocompleting expands it.
    type_str(&mut app, "function\nfun");
    app.run_action("autocomplete");
    assert_eq!(
        app.editor.active_tab().unwrap().text(),
        "function\nfunction"
    );
}

#[test]
fn macro_records_and_replays_editor_keys() {
    let mut app = app_at(Path::new("."));
    app.run_action("macro.record"); // start recording
    assert_eq!(app.macro_state, vix::app::MacroState::Recording);
    app.on_key(key('a'));
    app.on_key(key('b'));
    app.run_action("macro.record"); // stop
    assert_eq!(app.macro_state, vix::app::MacroState::Idle);
    assert_eq!(app.editor.active_tab().unwrap().text(), "ab");
    app.run_action("macro.play"); // replays "ab" at the cursor
    assert_eq!(app.editor.active_tab().unwrap().text(), "abab");
}

#[test]
#[cfg(feature = "script")]
fn accepting_trust_persists_and_loads_automatically_next_launch() {
    let dir = unique_dir("script-trust-accept");
    fs::create_dir_all(dir.join(".vix/scripts")).unwrap();
    fs::write(
        dir.join(".vix/scripts/greet.rhai"),
        r#"register_command("greet", "Greet", "h"); fn h() {}"#,
    )
    .unwrap();
    // Both "launches" share one session file, simulating a real restart --
    // `app_at` deliberately gives every call its own isolated file instead.
    let session_path = isolated_session_path();

    let mut app1 =
        App::new(dir.clone(), Settings::default()).with_session_path(session_path.clone());
    app1.load_scripts();
    app1.maybe_prompt_script_trust();
    assert!(app1.script_trust.is_some(), "should be prompted");
    arm_script_trust(&mut app1);
    app1.on_key(key('y'));
    assert!(app1.script_trust.is_none(), "answered");
    assert_eq!(
        loaded_script_command_count(&mut app1),
        1,
        "trusted, so it loads immediately"
    );

    let mut app2 = App::new(dir.clone(), Settings::default()).with_session_path(session_path);
    app2.load_scripts();
    app2.maybe_prompt_script_trust();
    assert!(
        app2.script_trust.is_none(),
        "already trusted -- no reprompt on a later launch"
    );
    assert_eq!(
        loaded_script_command_count(&mut app2),
        1,
        "trust persisted across the \"restart\""
    );
    fs::remove_dir_all(&dir).ok();
}

#[test]
#[cfg(feature = "script")]
fn declining_trust_persists_but_a_manual_reload_asks_again() {
    let dir = unique_dir("script-trust-decline");
    fs::create_dir_all(dir.join(".vix/scripts")).unwrap();
    fs::write(
        dir.join(".vix/scripts/greet.rhai"),
        r#"register_command("greet", "Greet", "h"); fn h() {}"#,
    )
    .unwrap();
    let session_path = isolated_session_path();

    let mut app1 =
        App::new(dir.clone(), Settings::default()).with_session_path(session_path.clone());
    app1.load_scripts();
    app1.maybe_prompt_script_trust();
    arm_script_trust(&mut app1);
    app1.on_key(key('n'));
    assert_eq!(
        loaded_script_command_count(&mut app1),
        0,
        "declined, so it stays unloaded"
    );

    let mut app2 = App::new(dir.clone(), Settings::default()).with_session_path(session_path);
    app2.load_scripts();
    app2.maybe_prompt_script_trust();
    assert!(
        app2.script_trust.is_none(),
        "a plain launch respects an already-recorded \"no\" -- it does not \
         ask every single time, which would defeat persisting the decision \
         at all"
    );
    assert_eq!(loaded_script_command_count(&mut app2), 0);

    // A manual reload, unlike a plain launch, re-asks -- the user's own way
    // to reconsider a workspace they'd declined.
    app2.run_action("script.reload");
    assert!(
        app2.script_trust.is_some(),
        "script.reload re-prompts even after a decline"
    );
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn column_ruler_toggles_and_renders() {
    use ratatui::{Terminal, backend::TestBackend};
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "some code here\n");
    app.run_action("toggle_ruler");
    assert!(app.visible.contains(vix::app::Visible::RULER));
    let mut term = Terminal::new(TestBackend::new(120, 20)).unwrap();
    term.draw(|f| vix::ui::draw(&mut app, f)).unwrap(); // ruler drawn, must not panic
    app.run_action("toggle_ruler");
    assert!(!app.visible.contains(vix::app::Visible::RULER));
}

#[test]
fn overwrite_mode_types_over_characters() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "abc");
    app.run_action("edit.go_first"); // cursor to start of line 0
    app.run_action("toggle_overwrite_mode");
    assert!(app.flags.contains(AppFlags::OVERWRITE));
    app.on_key(key('X'));
    // 'X' overwrites 'a' rather than inserting before it.
    assert_eq!(app.editor.active_tab().unwrap().text(), "Xbc");
    // At end-of-line it inserts normally.
    app.run_action("edit.line_end");
    app.on_key(key('Y'));
    assert_eq!(app.editor.active_tab().unwrap().text(), "XbcY");
}

#[test]
fn spawn_multi_cursor_below_adds_a_caret() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "ab\ncd\nef");
    app.run_action("edit.go_first"); // cursor to line 0, col 0
    app.run_action("spawn_multi_cursor_down");
    assert!(
        app.editor.active_tab().unwrap().editor.has_multi_carets(),
        "a caret was added below"
    );
}

#[test]
fn ctrl_d_adds_a_caret_and_edits_all_occurrences() {
    let mut app = app_at(Path::new("."));
    // The editor core's Ctrl+D. The Apple keymap claims that key for forward
    // delete, so drive this through a keymap that leaves it to the editor.
    app.settings.keymap = "vscode-macos".to_string();
    type_str(&mut app, "foo foo foo");
    // Cursor is at end; move to the start so the first word is "foo".
    app.on_key(ctrl('a')); // select all, then collapse to start via Left
    app.on_key(keycode(KeyCode::Left));
    // Ctrl+D selects the word, then again adds the next occurrence as a caret.
    app.on_key(ctrl('d'));
    app.on_key(ctrl('d'));
    app.on_key(ctrl('d'));
    assert!(
        app.editor.active_tab().unwrap().editor.has_multi_carets(),
        "carets added"
    );
    // Typing replaces every selected occurrence at once.
    type_str(&mut app, "bar");
    assert_eq!(app.editor.active_tab().unwrap().text(), "bar bar bar");
}

#[test]
fn enter_carries_indentation() {
    let mut app = app_at(Path::new("."));
    app.on_key(keycode(KeyCode::Tab));
    type_str(&mut app, "x\ny"); // Tab, 'x', Enter (auto-indent), 'y'
    assert_eq!(
        app.editor.active_tab().unwrap().lines(),
        vec!["    x", "    y"]
    );
}

#[test]
fn alt_down_moves_the_line_down() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "aaa\nbbb");
    app.on_key(keycode(KeyCode::Up)); // cursor onto line 0
    app.on_key(alt(KeyCode::Down));
    assert_eq!(app.editor.active_tab().unwrap().lines(), vec!["bbb", "aaa"]);
}

#[test]
fn alt_up_moves_the_line_up() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "aaa\nbbb"); // cursor on line 1
    app.on_key(alt(KeyCode::Up));
    assert_eq!(app.editor.active_tab().unwrap().lines(), vec!["bbb", "aaa"]);
}

#[test]
fn ctrl_bracket_jumps_to_matching_bracket() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "(x)"); // cursor just after ')'
    app.on_key(KeyEvent::new(KeyCode::Char(']'), KeyModifiers::CONTROL));
    assert_eq!(
        app.editor.active_tab().unwrap().editor.get_cursor(),
        0,
        "jumps to '('"
    );
}

#[test]
fn tab_inserts_spaces_by_default() {
    let mut app = app_at(Path::new(".")); // default: spaces, width 4
    app.on_key(keycode(KeyCode::Tab));
    app.on_key(key('x'));
    assert_eq!(
        app.editor.active_tab().unwrap().lines()[0],
        "    x",
        "Tab inserts 4 spaces"
    );
}

#[test]
fn tab_width_setting_controls_space_count() {
    let mut app = app_with({
        let mut s = Settings::default();
        s.tab_width = 2;
        s
    });
    app.on_key(keycode(KeyCode::Tab));
    app.on_key(key('y'));
    assert_eq!(
        app.editor.active_tab().unwrap().lines()[0],
        "  y",
        "tab_width=2 inserts 2 spaces"
    );
}

#[test]
fn indent_style_tabs_inserts_a_tab() {
    let mut app = app_with({
        let mut s = Settings::default();
        s.indent_style = "tabs".to_string();
        s
    });
    app.on_key(keycode(KeyCode::Tab));
    app.on_key(key('z'));
    assert_eq!(
        app.editor.active_tab().unwrap().lines()[0],
        "\tz",
        "tabs style inserts a tab"
    );
}

#[test]
fn types_into_buffer_and_marks_dirty() {
    let mut app = app_at(Path::new("."));
    assert!(!app.editor.active_tab().unwrap().dirty);
    for c in "hello".chars() {
        app.on_key(key(c));
    }
    let tab = app.editor.active_tab().unwrap();
    assert_eq!(tab.lines()[0], "hello");
    assert!(tab.dirty, "typing should mark the buffer dirty");
}

#[test]
fn open_edit_save_round_trip() {
    let dir = unique_dir("save");
    let file = dir.join("note.txt");
    fs::write(&file, "first line\nsecond line\n").unwrap();

    let mut app = app_at(&dir);
    app.open_initial(&file);
    assert_eq!(app.editor.active_tab().unwrap().lines()[0], "first line");

    // Move to end of the first line and append text.
    app.on_key(KeyEvent::new(KeyCode::End, KeyModifiers::NONE));
    for c in "!!!".chars() {
        app.on_key(key(c));
    }
    app.run_action("file.save");
    let saved = fs::read_to_string(&file).unwrap();
    assert!(saved.starts_with("first line!!!"), "got: {saved:?}");

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn edit_table_opens_edits_and_saves_csv() {
    let dir = unique_dir("table");
    let file = dir.join("data.csv");
    fs::write(&file, "name,age\nalice,30\nbob,25\n").unwrap();

    let mut app = app_at(&dir);
    app.open_initial(&file);

    app.run_action("tools.edit_table");
    assert!(
        app.edit.edit_table().is_some(),
        "table editor opened on the CSV buffer"
    );

    // Move to alice's age cell (row 1, col 1) and change 30 -> 31.
    app.on_key(keycode(KeyCode::Down));
    app.on_key(keycode(KeyCode::Right));
    app.on_key(keycode(KeyCode::Enter)); // begin edit, seeded with "30"
    app.on_key(keycode(KeyCode::Backspace));
    app.on_key(keycode(KeyCode::Backspace));
    for c in "31".chars() {
        app.on_key(key(c));
    }
    app.on_key(keycode(KeyCode::Enter)); // commit

    // Ctrl+S writes the grid back through the normal save flow.
    app.on_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL));
    let saved = fs::read_to_string(&file).unwrap();
    assert!(saved.contains("alice,31"), "edit persisted; got: {saved:?}");
    assert!(
        saved.contains("bob,25"),
        "other rows intact; got: {saved:?}"
    );

    // Esc closes the editor.
    app.on_key(keycode(KeyCode::Esc));
    assert!(
        app.edit.edit_table().is_none(),
        "Esc closes the table editor"
    );

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn edit_outline_opens_indents_and_saves() {
    // Distinct tag from `outline_panel_lists_symbols_and_jumps`'s `unique_dir`
    // call below (a different feature -- the prose outline *editor*, not the
    // symbol outline *panel*): `unique_dir` keys solely on tag + process id,
    // so a shared tag is a real same-path race under parallel test threads,
    // not just a naming coincidence (T143 found this the hard way).
    let dir = unique_dir("edit-outline");
    let file = dir.join("notes.txt");
    fs::write(&file, "A\nB\n  B1\nC\n").unwrap();

    let mut app = app_at(&dir);
    app.open_initial(&file);

    app.run_action("tools.edit_outline");
    assert!(
        app.edit.edit_outline().is_some(),
        "outline editor opened on the buffer"
    );

    // Move to B and indent it (with its child B1) under A via Tab.
    app.on_key(keycode(KeyCode::Down));
    app.on_key(keycode(KeyCode::Tab));

    // Ctrl+S writes the restructured outline back; indentation is regenerated.
    app.on_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL));
    let saved = fs::read_to_string(&file).unwrap();
    assert_eq!(
        saved, "A\n  B\n    B1\nC\n",
        "B indented under A; got: {saved:?}"
    );

    // Esc closes the editor.
    app.on_key(keycode(KeyCode::Esc));
    assert!(
        app.edit.edit_outline().is_none(),
        "Esc closes the outline editor"
    );

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn edit_json_opens_edits_and_saves() {
    let dir = unique_dir("ejson");
    let file = dir.join("data.json");
    fs::write(&file, "{\n  \"a\": 1\n}\n").unwrap();

    let mut app = app_at(&dir);
    app.open_initial(&file);
    app.run_action("tools.edit_json");
    assert!(app.edit.edit_value().is_some(), "JSON editor opened");

    app.on_key(keycode(KeyCode::Down)); // select "a"
    app.on_key(keycode(KeyCode::Enter)); // edit value
    app.on_key(keycode(KeyCode::Backspace));
    app.on_key(key('2'));
    app.on_key(keycode(KeyCode::Enter)); // commit
    app.on_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL));

    let saved = fs::read_to_string(&file).unwrap();
    assert!(
        saved.contains("\"a\": 2"),
        "value edit persisted; got: {saved:?}"
    );

    app.on_key(keycode(KeyCode::Esc));
    assert!(
        app.edit.edit_value().is_none(),
        "Esc closes the JSON editor"
    );
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn edit_json_parse_failure_names_the_real_problem() {
    // T543 (Run H): this used to show only a static "not valid JSON or
    // YAML" -- now the parser's own message (line/column included).
    let dir = unique_dir("ejson-bad");
    let file = dir.join("data.json");
    fs::write(&file, "{ not valid\n").unwrap();

    let mut app = app_at(&dir);
    app.open_initial(&file);
    app.run_action("tools.edit_json");
    assert!(app.edit.edit_value().is_none(), "the editor did not open");
    let text = app
        .messages
        .items
        .last()
        .map_or_default(|m| m.text.as_str());
    assert!(
        text.to_lowercase().contains("line"),
        "the parser's own diagnostic names a location, not just a generic \
         message: {text:?}"
    );
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn edit_bytes_opens_overwrites_and_saves() {
    let dir = unique_dir("ebytes");
    let file = dir.join("b.txt");
    fs::write(&file, "hello").unwrap();

    let mut app = app_at(&dir);
    app.open_initial(&file);
    app.run_action("tools.edit_bytes");
    assert!(app.edit.edit_bytes().is_some(), "byte editor opened");

    // Overwrite the first byte 'h' (0x68) with 0x41 = 'A' by typing "41".
    app.on_key(key('4'));
    app.on_key(key('1'));
    app.on_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL));

    let saved = fs::read_to_string(&file).unwrap();
    assert!(
        saved.starts_with("Aello"),
        "byte overwrite persisted; got: {saved:?}"
    );

    app.on_key(keycode(KeyCode::Esc));
    assert!(
        app.edit.edit_bytes().is_none(),
        "Esc closes the byte editor"
    );
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn insert_lorem_and_datetime_presets() {
    let mut app = app_at(Path::new("."));
    app.run_action("tools.insert.lorem.words");
    assert!(
        app.editor
            .active_tab()
            .unwrap()
            .text()
            .starts_with("Lorem ipsum"),
        "lorem words inserted"
    );

    let mut app = app_at(Path::new("."));
    app.run_action("tools.insert.datetime.epoch");
    let epoch = app.editor.active_tab().unwrap().text();
    assert!(
        !epoch.is_empty() && epoch.chars().all(|c| c.is_ascii_digit()),
        "epoch is all digits: {epoch:?}"
    );

    let mut app = app_at(Path::new("."));
    app.run_action("tools.insert.datetime.rfc3339");
    let rfc = app.editor.active_tab().unwrap().text();
    assert!(
        rfc.contains('T') && rfc.contains(':'),
        "rfc3339 date-time shape: {rfc:?}"
    );
}

#[test]
fn qrcode_overlay_generates_and_closes() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "https://example.com");
    app.run_action("tools.qrcode");
    assert!(
        app.qrcode.as_ref().is_some_and(|art| !art.is_empty()),
        "QR overlay rendered from the current line"
    );
    app.on_key(keycode(KeyCode::Esc));
    assert!(app.qrcode.is_none(), "Esc closes the QR overlay");
}

#[test]
fn zen_mode_hides_then_restores_chrome() {
    let mut app = app_at(Path::new("."));
    app.visible.set(vix::app::Visible::EXPLORER, true);
    app.visible.set(vix::app::Visible::MESSAGES, true);
    app.visible.set(vix::app::Visible::STATUS_BAR, true);
    app.visible.set(vix::app::Visible::BOTTOM_DOCK, true);

    app.run_action("view.zen");
    assert!(app.is_zen(), "zen mode on");
    assert!(
        !app.visible.contains(vix::app::Visible::EXPLORER)
            && !app.visible.contains(vix::app::Visible::MESSAGES)
            && !app.visible.contains(vix::app::Visible::STATUS_BAR)
            && !app.visible.contains(vix::app::Visible::BOTTOM_DOCK),
        "zen hides the chrome"
    );

    app.run_action("view.zen");
    assert!(!app.is_zen(), "zen mode off");
    assert!(
        app.visible.contains(vix::app::Visible::EXPLORER)
            && app.visible.contains(vix::app::Visible::MESSAGES)
            && app.visible.contains(vix::app::Visible::STATUS_BAR)
            && app.visible.contains(vix::app::Visible::BOTTOM_DOCK),
        "zen restores prior visibility"
    );
}

#[test]
fn column_select_block_edits_multiple_lines() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "aa\nbb\ncc");
    app.run_action("edit.go_first"); // cursor to buffer start (line 0, col 0)
    app.on_key(KeyEvent::new(
        KeyCode::Down,
        KeyModifiers::ALT | KeyModifiers::SHIFT,
    ));
    app.on_key(KeyEvent::new(
        KeyCode::Down,
        KeyModifiers::ALT | KeyModifiers::SHIFT,
    ));
    assert!(
        app.editor.active_tab().unwrap().editor.has_multi_carets(),
        "Alt+Shift+Down builds a vertical block of carets"
    );
    app.on_key(key('X')); // type at every caret
    assert_eq!(
        app.editor.active_tab().unwrap().text(),
        "Xaa\nXbb\nXcc",
        "block insert lands on each line"
    );
}

#[test]
fn select_all_occurrences_creates_multi_carets() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "foo bar foo baz foo");
    app.on_key(keycode(KeyCode::Home)); // cursor onto the first "foo"
    app.run_action("edit.select_all_occurrences");
    assert!(
        app.editor.active_tab().unwrap().editor.has_multi_carets(),
        "every occurrence becomes a caret"
    );
}

#[test]
fn breadcrumb_shows_file_and_enclosing_symbol() {
    let dir = unique_dir("crumb");
    let file = dir.join("m.rs");
    fs::write(&file, "fn alpha() {}\nfn beta() {\n    let x = 1;\n}\n").unwrap();
    let mut app = app_at(&dir);
    app.open_initial(&file);
    app.on_key(keycode(KeyCode::Down));
    app.on_key(keycode(KeyCode::Down)); // cursor on line 3, inside beta

    app.run_action("view.breadcrumbs");
    assert!(
        app.visible.contains(vix::app::Visible::BREADCRUMBS),
        "breadcrumb bar toggled on"
    );
    let crumb = app.breadcrumb();
    assert!(crumb.starts_with("m.rs"), "shows the file name: {crumb:?}");
    assert!(
        crumb.contains("beta"),
        "shows the enclosing symbol: {crumb:?}"
    );

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn on_save_toggles_flip_settings() {
    let mut app = app_at(Path::new("."));
    let trim = app.settings.save.trim_trailing_whitespace;
    app.run_action("view.trim_on_save");
    assert_eq!(
        app.settings.save.trim_trailing_whitespace, !trim,
        "trim-on-save toggled"
    );

    let nl = app.settings.save.ensure_final_newline;
    app.run_action("view.final_newline_on_save");
    assert_eq!(
        app.settings.save.ensure_final_newline, !nl,
        "final-newline-on-save toggled"
    );
}

#[test]
fn smart_home_toggles_first_nonblank_and_column0() {
    let dir = unique_dir("smarthome");
    let file = dir.join("h.txt");
    fs::write(&file, "    hello\n").unwrap(); // four-space indent
    let mut app = app_at(&dir);
    app.open_initial(&file);

    app.on_key(keycode(KeyCode::End));
    assert_eq!(app.editor.cursor_1based().1, 10, "end of '    hello'");
    // First Home -> first non-blank (column index 4 -> 1-based 5).
    app.on_key(keycode(KeyCode::Home));
    assert_eq!(
        app.editor.cursor_1based().1,
        5,
        "Home jumps to first non-blank"
    );
    // Second Home -> column 0.
    app.on_key(keycode(KeyCode::Home));
    assert_eq!(
        app.editor.cursor_1based().1,
        1,
        "Home again jumps to column 0"
    );
    // Third Home -> back to first non-blank.
    app.on_key(keycode(KeyCode::Home));
    assert_eq!(
        app.editor.cursor_1based().1,
        5,
        "toggles back to first non-blank"
    );

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn save_trims_trailing_whitespace_by_default() {
    let dir = unique_dir("trim");
    let file = dir.join("t.txt");
    fs::write(&file, "abc\n").unwrap();
    let mut app = app_at(&dir);
    app.open_initial(&file);
    app.on_key(keycode(KeyCode::End));
    for _ in 0..3 {
        app.on_key(key(' '));
    }
    app.run_action("file.save");
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "abc\n",
        "trailing spaces trimmed"
    );
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn save_ensures_final_newline_by_default() {
    let dir = unique_dir("newline");
    let file = dir.join("n.txt");
    fs::write(&file, "abc").unwrap(); // no trailing newline
    let mut app = app_at(&dir);
    app.open_initial(&file);
    app.run_action("file.save");
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "abc\n",
        "final newline added"
    );
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn save_respects_disabled_normalization() {
    let dir = unique_dir("rawsave");
    let file = dir.join("r.txt");
    fs::write(&file, "abc").unwrap(); // no trailing newline
    let mut app = app_at(&dir);
    app.settings.save.trim_trailing_whitespace = false;
    app.settings.save.ensure_final_newline = false;
    app.open_initial(&file);
    app.on_key(keycode(KeyCode::End));
    for _ in 0..2 {
        app.on_key(key(' '));
    }
    app.run_action("file.save");
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "abc  ",
        "no trim and no final newline when both disabled"
    );
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn new_and_close_keep_one_buffer() {
    let mut app = app_at(Path::new("."));
    app.run_action("file.new");
    app.run_action("file.new");
    assert_eq!(app.editor.tabs.len(), 3);
    app.run_action("file.close");
    app.run_action("file.close");
    app.run_action("file.close");
    assert_eq!(app.editor.tabs.len(), 1, "always keeps one buffer open");
}

#[test]
fn goto_line_moves_cursor() {
    let dir = unique_dir("goto");
    let file = dir.join("many.txt");
    fs::write(&file, "a\nb\nc\nd\ne\n").unwrap();
    let mut app = app_at(&dir);
    app.open_initial(&file);
    app.editor.goto(4, Some(1), Rect::new(0, 0, 80, 24));
    assert_eq!(app.editor.cursor_1based().0, 4);
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn quit_action_sets_flag() {
    let mut app = app_at(Path::new("."));
    app.on_key(ctrl('q'));
    assert!(app.flags.contains(AppFlags::SHOULD_QUIT));
}

#[test]
fn view_time_zone_action_sets_active_zone() {
    let mut app = app_at(Path::new("."));
    app.run_action("view.time_zone:America/New_York");
    assert_eq!(app.settings.time_zone, "America/New_York");
    app.run_action("view.time_zone:Not/AZone"); // unknown ignored
    assert_eq!(app.settings.time_zone, "America/New_York");
    app.run_action("view.time_zone:UTC"); // restore the process-global active zone
}

#[test]
fn line_number_toggle() {
    let mut app = app_at(Path::new("."));
    let before = app.editor.flags.contains(vix::editor::Flags::LINE_NUMBERS);
    app.run_action("tools.line_numbers");
    assert_ne!(
        before,
        app.editor.flags.contains(vix::editor::Flags::LINE_NUMBERS)
    );
}

#[test]
fn visible_whitespace_toggle() {
    let mut app = app_at(Path::new("."));
    // Off by default; the action toggles it and persists the setting.
    assert!(
        !app.editor
            .flags
            .contains(vix::editor::Flags::SHOW_WHITESPACE)
    );
    assert!(!app.settings.gutter.show_whitespace);
    app.run_action("view.whitespace");
    assert!(
        app.editor
            .flags
            .contains(vix::editor::Flags::SHOW_WHITESPACE),
        "toggles visible whitespace on"
    );
    assert!(
        app.settings.gutter.show_whitespace,
        "persists the new setting"
    );
    app.run_action("view.whitespace");
    assert!(
        !app.editor
            .flags
            .contains(vix::editor::Flags::SHOW_WHITESPACE),
        "toggles back off"
    );
}

#[test]
fn status_bar_info_accessors() {
    let dir = unique_dir("statusinfo");
    let file = dir.join("s.rs");
    fs::write(&file, "fn main() {}\n").unwrap();
    let mut app = app_at(&dir);
    app.open_initial(&file);
    let tab = app.editor.active_tab().unwrap();
    assert_eq!(tab.editor.language(), "rust", "language from extension");
    assert_eq!(tab.editor.line_ending(), "LF");
    assert!(
        tab.editor.selection_span().is_none(),
        "no selection initially"
    );
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn line_ending_detects_crlf() {
    let dir = unique_dir("crlf");
    let file = dir.join("c.txt");
    fs::write(&file, "a\r\nb\r\n").unwrap();
    let mut app = app_at(&dir);
    app.open_initial(&file);
    assert_eq!(
        app.editor.active_tab().unwrap().editor.line_ending(),
        "CRLF"
    );
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn soft_wrap_toggle() {
    let mut app = app_at(Path::new("."));
    assert!(
        !app.editor.flags.contains(vix::editor::Flags::SOFT_WRAP),
        "off by default"
    );
    assert!(!app.settings.editor_visual.soft_wrap);
    app.run_action("view.soft_wrap");
    assert!(
        app.editor.flags.contains(vix::editor::Flags::SOFT_WRAP),
        "toggles soft wrap on"
    );
    assert!(app.settings.editor_visual.soft_wrap, "persists the setting");
    app.run_action("view.soft_wrap");
    assert!(
        !app.editor.flags.contains(vix::editor::Flags::SOFT_WRAP),
        "toggles back off"
    );
}

#[test]
fn toggle_comment_round_trips_and_is_undoable() {
    let mut app = app_at(Path::new("."));
    for c in "hello".chars() {
        app.on_key(key(c));
    }
    // A new (untitled) buffer uses the default `//` token.
    app.run_action("edit.toggle_comment");
    assert_eq!(app.editor.active_tab().unwrap().lines()[0], "//hello");
    assert!(app.editor.active_tab().unwrap().dirty);
    // Toggling again removes it.
    app.run_action("edit.toggle_comment");
    assert_eq!(
        app.editor.active_tab().unwrap().lines()[0],
        "hello",
        "second toggle uncomments"
    );
    // And the whole thing is a single undoable edit.
    app.run_action("edit.toggle_comment");
    app.run_action("edit.undo");
    assert_eq!(
        app.editor.active_tab().unwrap().lines()[0],
        "hello",
        "undo reverts the comment"
    );
}

#[test]
fn ctrl_slash_toggles_comment() {
    let mut app = app_at(Path::new("."));
    app.on_key(key('x'));
    app.on_key(ctrl('/'));
    assert_eq!(app.editor.active_tab().unwrap().lines()[0], "//x");
}

#[test]
fn toggle_comment_uses_language_token() {
    let dir = unique_dir("comment");
    let file = dir.join("c.toml");
    fs::write(&file, "key = 1\n").unwrap();
    let mut app = app_at(&dir);
    app.open_initial(&file);
    app.run_action("edit.toggle_comment");
    assert_eq!(
        app.editor.active_tab().unwrap().lines()[0],
        "#key = 1",
        "TOML uses #"
    );
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn goto_symbol_mode_lists_and_jumps() {
    let dir = unique_dir("symbols");
    let file = dir.join("s.rs");
    fs::write(
        &file,
        "fn alpha() {}\nlet x = 1;\nstruct Beta {}\nfn gamma() {}\n",
    )
    .unwrap();
    let mut app = app_at(&dir);
    app.open_initial(&file);

    app.run_action("nav.goto_symbol");
    let p = app.palette.as_ref().expect("palette open");
    assert!(
        matches!(p.mode(), vix::palette::Mode::Symbols),
        "@ enters symbols mode"
    );
    assert_eq!(
        p.entries.len(),
        3,
        "three declarations (the `let` is excluded)"
    );

    // Filter to a single symbol, then jump to it.
    for c in "gamma".chars() {
        app.on_key(key(c));
    }
    assert_eq!(app.palette.as_ref().unwrap().entries.len(), 1);
    app.on_key(keycode(KeyCode::Enter));
    assert!(
        app.palette.is_none(),
        "Enter accepts and closes the palette"
    );
    assert_eq!(app.editor.cursor_1based().0, 4, "jumped to gamma's line");

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn help_overlay_toggles() {
    let mut app = app_at(Path::new("."));
    assert!(app.help.is_none());
    app.on_key(KeyEvent::new(KeyCode::F(1), KeyModifiers::NONE));
    assert!(app.help.is_some(), "F1 opens the help overlay");
    app.on_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert!(app.help.is_none(), "Esc closes the help overlay");
}

#[test]
fn help_overlay_lists_all_active_shortcuts_and_sorts() {
    use vix::keyboard_shortcut_panel::Column;
    let mut app = app_at(Path::new("."));
    app.on_key(KeyEvent::new(KeyCode::F(1), KeyModifiers::NONE));
    let h = app.help.as_ref().expect("open");
    // Curated global rows and menu accelerators are both present.
    assert!(
        h.rows.iter().any(|s| s.keys == "Ctrl P"),
        "curated global row present"
    );
    assert!(
        h.rows.iter().any(|s| s.keys == "Ctrl Shift T"),
        "menu accelerator (File → Reopen Closed) present"
    );
    // Typing filters both columns; header toggles sort the table.
    let total = h.len();
    for c in "ctrl s".chars() {
        app.on_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }
    let h = app.help.as_ref().unwrap();
    assert!(h.len() < total, "filter narrows the list");
    let h = app.help.as_mut().unwrap();
    h.query.clear();
    h.toggle_sort(Column::Keys);
    let asc: Vec<String> = h
        .matches()
        .iter()
        .map(|&i| h.rows[i].keys.clone())
        .collect();
    h.toggle_sort(Column::Keys);
    let desc: Vec<String> = h
        .matches()
        .iter()
        .map(|&i| h.rows[i].keys.clone())
        .collect();
    let mut rev = desc;
    rev.reverse();
    assert_eq!(asc, rev, "second click flips the order");
}

#[test]
fn new_overlays_render_without_panicking() {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    let dir = unique_dir("overlaydraw");
    fs::write(dir.join("a.txt"), "hello").unwrap();
    let mut app = app_at(&dir);
    let mut term = Terminal::new(TestBackend::new(100, 30)).unwrap();

    // File browser (File → Open…).
    app.run_action("file.open");
    assert!(app.file_browser.is_some());
    term.draw(|f| vix::ui::draw(&mut app, f)).unwrap();
    assert!(
        app.layout.file_browser.height > 0,
        "browser rows rect recorded"
    );
    app.on_key(esc());

    // Keyboard shortcuts (Help → Keyboard Shortcuts…), sorted by keys.
    app.run_action("help.shortcuts");
    if let Some(h) = app.help.as_mut() {
        h.toggle_sort(vix::keyboard_shortcut_panel::Column::Keys);
    }
    term.draw(|f| vix::ui::draw(&mut app, f)).unwrap();
    assert!(
        app.layout.help_headers[0].width > 0 && app.layout.help_headers[1].width > 0,
        "clickable header rects recorded"
    );
    app.on_key(esc());

    // Multi-column recent chooser (File → Open Recent…).
    app.settings
        .recent_files
        .push(dir.join("a.txt").display().to_string());
    app.run_action("file.open_recent");
    assert!(app.chooser.recent().is_some());
    term.draw(|f| vix::ui::draw(&mut app, f)).unwrap();

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn fuzzy_matches_space_separated_terms() {
    assert!(fuzzy_match("features/groups/view.tsx", "feat group"));
    assert!(fuzzy_match("/etc/hosts", "etc hosts"));
    assert!(fuzzy_match("src/save_file.rs", "save file"));
    assert!(!fuzzy_match("src/main.rs", "zzz"));
}

#[test]
fn parses_path_line_col() {
    assert_eq!(
        parse_path_target("src/main.rs:42:10"),
        ("src/main.rs".to_string(), Some((42, 10)))
    );
    assert_eq!(
        parse_path_target("src/main.rs:42"),
        ("src/main.rs".to_string(), Some((42, 1)))
    );
    assert_eq!(
        parse_path_target("src/main.rs"),
        ("src/main.rs".to_string(), None)
    );
}

#[test]
fn reopen_closed_tab_restores_the_last_closed_file() {
    let dir = unique_dir("reopen");
    fs::write(dir.join("a.txt"), "aaa").unwrap();
    fs::write(dir.join("b.txt"), "bbb").unwrap();
    let mut app = app_at(&dir);
    app.open_initial(&dir.join("a.txt"));
    app.open_initial(&dir.join("b.txt")); // active: b.txt

    // Close b.txt, then reopen it.
    app.run_action("file.close");
    assert!(
        !app.editor
            .tabs
            .iter()
            .any(|t| t.path.as_deref() == Some(dir.join("b.txt").as_path())),
        "b.txt is closed"
    );
    app.run_action("file.reopen_closed");
    assert!(
        app.editor.tabs.iter().any(|t| t.path.as_deref()
            == Some(dunce::canonicalize(dir.join("b.txt")).unwrap().as_path())),
        "b.txt is reopened"
    );
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn close_all_tabs_leaves_one_empty_buffer() {
    let dir = unique_dir("closeall");
    fs::write(dir.join("a.txt"), "aaa").unwrap();
    fs::write(dir.join("b.txt"), "bbb").unwrap();
    let mut app = app_at(&dir);
    app.open_initial(&dir.join("a.txt"));
    app.open_initial(&dir.join("b.txt"));
    assert!(app.editor.tabs.len() >= 2, "two files are open");

    app.run_action("file.close_all");

    assert_eq!(app.editor.tabs.len(), 1, "exactly one buffer remains");
    let t = app.editor.active_tab().unwrap();
    assert!(t.path.is_none(), "the remaining buffer is untitled");
    assert!(t.text().is_empty(), "the remaining buffer is empty");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn iso_formats_have_expected_shape() {
    let now = clock::now_local();
    let utc = clock::utc_iso(&now);
    assert_eq!(utc.len(), 20, "{utc}"); // YYYY-MM-DDTHH:MM:SSZ
    assert!(utc.ends_with('Z'));
    assert_eq!(&utc[4..5], "-");
    assert_eq!(&utc[10..11], "T");

    let week = clock::iso_week_date(&now);
    assert!(week.contains("-W"), "{week}"); // YYYY-Www-D
    let day = week.chars().last().unwrap();
    assert!(('1'..='7').contains(&day), "weekday digit: {week}");

    let clk = clock::local_clock(&now);
    assert_eq!(clk.len(), 8, "{clk}"); // HH:MM:SS

    let local = clock::local_datetime(&now);
    assert_eq!(local.len(), 19, "{local}"); // YYYY-MM-DD HH:MM:SS

    let grid = calendar::month_grid(now.date());
    let count: usize = grid.weeks.iter().flatten().filter(|c| c.is_some()).count();
    assert!((28..=31).contains(&count), "days in month: {count}");
}

#[test]
fn narrow_editor_does_not_panic() {
    // The code editor's focus() underflows on tiny widths; the app clamps the
    // viewport it hands over, so typing into a 5-column editor must not panic.
    let mut app = App::new(PathBuf::from("."), Settings::default());
    app.layout.editor = Rect::new(0, 0, 5, 3);
    for c in "abc".chars() {
        app.on_key(key(c));
    }
    // Go-to-line through the command palette also routes through the clamp.
    app.on_key(ctrl('p'));
    for c in ":1".chars() {
        app.on_key(key(c));
    }
    app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(app.editor.active_tab().unwrap().lines()[0], "abc");
}

#[test]
fn toggle_status_bar_action_flips_and_persists() {
    let mut app = app_at(Path::new("."));
    assert!(
        app.visible.contains(vix::app::Visible::STATUS_BAR),
        "the status bar is shown by default"
    );
    app.run_action("view.status_bar");
    assert!(
        !app.visible.contains(vix::app::Visible::STATUS_BAR),
        "the action hides the status bar"
    );
    assert!(
        !app.settings.secondary_panels.show_status_bar,
        "the choice persists in settings"
    );
    app.run_action("view.status_bar");
    assert!(
        app.visible.contains(vix::app::Visible::STATUS_BAR),
        "toggling again shows it"
    );
}

#[test]
fn toggle_scrollbar_flips_persists_and_reclaims_the_column() {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    let mut app = app_at(Path::new("."));
    let mut term = Terminal::new(TestBackend::new(80, 24)).unwrap();

    term.draw(|f| vix::ui::draw(&mut app, f)).unwrap();
    assert!(
        app.visible.contains(vix::app::Visible::SCROLLBAR),
        "shown by default"
    );
    let with = app.layout.editor.width;
    assert!(app.layout.scrollbar.width > 0, "scrollbar has a column");

    app.run_action("view.scrollbar"); // hide it
    assert!(!app.visible.contains(vix::app::Visible::SCROLLBAR));
    assert!(!app.settings.viewport.show_scrollbar, "choice persists");
    term.draw(|f| vix::ui::draw(&mut app, f)).unwrap();
    assert_eq!(app.layout.scrollbar.width, 0, "scrollbar column collapses");
    assert_eq!(
        app.layout.editor.width,
        with + 1,
        "the text reclaims the column"
    );
}

#[test]
fn clock_box_inserts_a_time_row() {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    let mut app = app_at(Path::new("."));
    app.run_action("tools.clock");
    assert!(
        app.visible.contains(vix::app::Visible::CLOCK),
        "the action opens the clock box"
    );
    let mut term = Terminal::new(TestBackend::new(80, 24)).unwrap();
    term.draw(|f| vix::ui::draw(&mut app, f)).unwrap();
    let r = app.layout.clock;
    assert!(r.width > 0, "the clock rect was recorded");

    // Click the first row (local date-time): inserts a date-time; the box stays
    // open so several values can be picked.
    app.on_mouse(click(r.x + 1, r.y));
    let text = app.editor.active_tab().unwrap().text();
    assert!(
        text.contains(':') && text.contains('-'),
        "inserted a date-time: {text:?}"
    );
    assert!(
        app.visible.contains(vix::app::Visible::CLOCK),
        "a row click keeps the clock box open"
    );

    // A click outside the box closes it.
    app.on_mouse(click(0, 23));
    assert!(
        !app.visible.contains(vix::app::Visible::CLOCK),
        "an outside click closes the clock box"
    );
}

#[test]
#[cfg(feature = "tasks")]
fn run_command_streams_output_to_bottom_dock() {
    let mut app = app_at(Path::new("."));
    app.run_action("tools.run_command");
    assert!(app.prompt.is_some(), "the action opens a command prompt");
    for c in "echo hello-vix".chars() {
        app.on_key(key(c));
    }
    app.on_key(keycode(KeyCode::Enter));

    assert!(app.prompt.is_none(), "Enter runs and closes the prompt");
    assert!(
        app.visible.contains(vix::app::Visible::BOTTOM_DOCK),
        "running shows the bottom dock"
    );

    // The command runs in a background thread; drain it like the event loop does.
    wait_until(
        &mut app,
        App::poll_command,
        |a| !a.command_running(),
        std::time::Duration::from_secs(10),
    );
    app.poll_command();

    let out = app.bottom_dock.lines.join("\n");
    assert!(
        out.contains("$ echo hello-vix"),
        "echoes the command: {out:?}"
    );
    assert!(out.contains("hello-vix"), "shows the output: {out:?}");
    assert!(out.contains("[exit 0]"), "shows the exit code: {out:?}");
}

#[test]
#[cfg(feature = "tasks")]
fn run_command_merges_stderr_into_the_captured_output() {
    // T547: `run_command_in` groups a `;`/`&&`-chained command before
    // redirecting (`{ … ; } 2>&1` on Unix, `cmd.exe`'s own `( … ) 2>&1` on
    // Windows) so the redirect covers every stage, not just the last one --
    // exercised here with a two-statement command, one line to each stream.
    // `&` chains sequentially in `cmd.exe` but backgrounds the preceding
    // command in `sh`, so the two forms aren't interchangeable; built
    // per-platform to test each shell's own real chaining syntax rather
    // than assume portability that doesn't exist.
    let mut app = app_at(Path::new("."));
    app.run_action("tools.run_command");
    assert!(app.prompt.is_some());
    let cmd = if cfg!(windows) {
        "echo out-line & echo err-line 1>&2"
    } else {
        "echo out-line; echo err-line >&2"
    };
    for c in cmd.chars() {
        app.on_key(key(c));
    }
    app.on_key(keycode(KeyCode::Enter));

    wait_until(
        &mut app,
        App::poll_command,
        |a| !a.command_running(),
        std::time::Duration::from_secs(10),
    );
    app.poll_command();

    let out = app.bottom_dock.lines.join("\n");
    assert!(out.contains("out-line"), "stdout line present: {out:?}");
    assert!(
        out.contains("err-line"),
        "stderr line merged in too: {out:?}"
    );
}

#[test]
fn bell_on_command_done_is_off_by_default() {
    // T557: confirms the setting's own default, and that a command still
    // completes normally with it untouched -- the byte `ring_bell` would
    // write isn't itself observable from here (it goes to the real
    // process stdout, which `cargo test` captures, not a value this test
    // can intercept), so this -- like the pre-existing `terminal_zoom`,
    // which writes escape sequences the same way with no test of its own
    // for the literal bytes -- verifies the gate's trigger condition
    // rather than the write.
    let app = app_at(Path::new("."));
    assert!(!app.settings.accessibility.bell_on_command_done);
}

#[test]
#[cfg(feature = "tasks")]
fn run_command_completes_normally_with_the_bell_setting_on() {
    // Proves turning `bell_on_command_done` on doesn't break the command
    // pipeline itself (hang, panic, or otherwise interfere) -- see
    // `bell_on_command_done_is_off_by_default` for why the actual bell
    // byte isn't asserted on directly.
    let settings = {
        let mut s = Settings::default();
        s.accessibility.bell_on_command_done = true;
        s
    };
    let mut app = app_at_with(Path::new("."), settings);
    app.run_action("tools.run_command");
    for c in "echo hello-vix".chars() {
        app.on_key(key(c));
    }
    app.on_key(keycode(KeyCode::Enter));

    wait_until(
        &mut app,
        App::poll_command,
        |a| !a.command_running(),
        std::time::Duration::from_secs(10),
    );
    app.poll_command();

    let out = app.bottom_dock.lines.join("\n");
    assert!(out.contains("[exit 0]"), "command still completed: {out:?}");
}

#[test]
#[cfg(feature = "tasks")]
fn cancel_command_kills_a_running_command() {
    let mut app = app_at(Path::new("."));
    app.run_action("tools.run_command");
    for c in "sleep 5".chars() {
        app.on_key(key(c));
    }
    app.on_key(keycode(KeyCode::Enter));
    assert!(app.command_running(), "the command is running");

    app.run_action("tools.cancel_command");
    // A generous budget (10s): killing and reaping a child process can lag
    // well past typical polling on a loaded/shared CI runner, and this test
    // has been observed to flake at a tighter budget on GitHub's runners
    // even though it is instant locally.
    wait_until(
        &mut app,
        App::poll_command,
        |a| !a.command_running(),
        std::time::Duration::from_secs(10),
    );
    assert!(!app.command_running(), "cancel ended the command");
    let out = app.bottom_dock.lines.join("\n");
    assert!(
        out.contains("[cancelled]"),
        "shows it was cancelled: {out:?}"
    );
}

#[test]
fn clicking_a_dock_location_jumps_to_it() {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    let dir = unique_dir("dockjump");
    let file = dir.join("hit.txt");
    fs::write(&file, "a\nb\nTARGET\nd\n").unwrap();
    let mut app = app_at(&dir);
    // The bottom dock is shown by default.
    // A grep-style line: path:line:col:text (pointing at line 3).
    app.bottom_dock
        .push(format!("{}:3:1: TARGET", file.display()));
    let mut term = Terminal::new(TestBackend::new(80, 24)).unwrap();
    term.draw(|f| vix::ui::draw(&mut app, f)).unwrap();

    let r = app.layout.bottom_dock;
    app.on_mouse(click(r.x + 1, r.y + 1)); // first content row = the line

    let tab = app.editor.active_tab().unwrap();
    assert_eq!(
        tab.path.as_deref(),
        Some(dunce::canonicalize(&file).unwrap().as_path()),
        "opened the file"
    );
    assert_eq!(tab.cursor_1based().0, 3, "jumped to line 3");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn bottom_dock_top_edge_drag_resizes() {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    let mut app = app_at(Path::new("."));
    let mut term = Terminal::new(TestBackend::new(80, 40)).unwrap();
    term.draw(|f| vix::ui::draw(&mut app, f)).unwrap();

    let r = app.layout.bottom_dock;
    let before = app.settings.bottom_dock_height;
    // Press the top edge and drag up four rows → taller.
    app.on_mouse(mouse(MouseEventKind::Down(MouseButton::Left), r.x + 1, r.y));
    app.on_mouse(mouse(
        MouseEventKind::Drag(MouseButton::Left),
        r.x + 1,
        r.y - 4,
    ));
    assert!(
        app.settings.bottom_dock_height > before,
        "dragging the top edge up grows the dock"
    );
    app.on_mouse(mouse(
        MouseEventKind::Up(MouseButton::Left),
        r.x + 1,
        r.y - 4,
    ));

    // Re-render so the dock rect reflects the new height, then drag down → shorter.
    term.draw(|f| vix::ui::draw(&mut app, f)).unwrap();
    let grown = app.settings.bottom_dock_height;
    let r2 = app.layout.bottom_dock;
    app.on_mouse(mouse(
        MouseEventKind::Down(MouseButton::Left),
        r2.x + 1,
        r2.y,
    ));
    app.on_mouse(mouse(
        MouseEventKind::Drag(MouseButton::Left),
        r2.x + 1,
        r2.y + 3,
    ));
    assert!(
        app.settings.bottom_dock_height < grown,
        "dragging the top edge down shrinks it"
    );
}

#[test]
fn bottom_dock_focus_and_scroll() {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    let mut app = app_at(Path::new("."));
    for i in 0..50 {
        app.bottom_dock.push(format!("line {i}"));
    }
    let mut term = Terminal::new(TestBackend::new(80, 24)).unwrap();
    term.draw(|f| vix::ui::draw(&mut app, f)).unwrap();
    let r = app.layout.bottom_dock;
    assert!(r.height > 0, "the dock rect was recorded");

    // A click focuses the dock; it starts pinned to the bottom.
    app.on_mouse(click(r.x + 1, r.y + 1));
    assert_eq!(app.focus, vix::app::Focus::BottomDock);
    let pinned = app.bottom_dock.scroll;

    // Up / wheel scroll back through the buffer.
    app.on_key(keycode(KeyCode::Up));
    assert!(app.bottom_dock.scroll < pinned, "Up scrolls back");
    app.on_mouse(mouse(MouseEventKind::ScrollUp, r.x + 1, r.y + 1));
    let after_wheel = app.bottom_dock.scroll;
    app.on_key(keycode(KeyCode::Home));
    assert_eq!(app.bottom_dock.scroll, 0, "Home jumps to the top");
    assert!(after_wheel < pinned);

    // Esc returns focus to the editor.
    app.on_key(esc());
    assert_eq!(app.focus, vix::app::Focus::Editor);
}

#[test]
fn toggle_bottom_dock_flips_persists_and_renders() {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    let mut app = app_at(Path::new("."));
    // All three docks (left explorer, right messages, bottom) show by default.
    assert!(
        app.visible.contains(vix::app::Visible::BOTTOM_DOCK),
        "shown by default"
    );
    assert!(
        app.visible.contains(vix::app::Visible::EXPLORER)
            && app.visible.contains(vix::app::Visible::MESSAGES),
        "side docks default on"
    );

    app.run_action("view.bottom_dock");
    assert!(
        !app.visible.contains(vix::app::Visible::BOTTOM_DOCK),
        "the action hides the bottom dock"
    );
    assert!(!app.settings.panels.show_bottom_dock, "the choice persists");

    app.run_action("view.bottom_dock");
    assert!(
        app.visible.contains(vix::app::Visible::BOTTOM_DOCK),
        "toggling again shows it"
    );

    // The dock buffers lines and renders without panicking.
    app.bottom_dock.push("hello from the bottom dock");
    let mut term = Terminal::new(TestBackend::new(80, 24)).unwrap();
    term.draw(|f| vix::ui::draw(&mut app, f)).unwrap();
}

#[test]
fn draw_handles_a_hidden_status_bar() {
    // A full render with the status bar hidden must lay out and paint without
    // panicking (the body row now consumes the freed line).
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    let mut app = app_at(Path::new("."));
    app.run_action("view.status_bar"); // hide it
    let mut term = Terminal::new(TestBackend::new(80, 24)).unwrap();
    term.draw(|f| vix::ui::draw(&mut app, f)).unwrap();
}

#[test]
fn unique_copy_name_suffixes() {
    let dir = unique_dir("uniq");
    fs::write(dir.join("a.txt"), "x").unwrap();
    let got = fileops::unique_copy_name(&dir, &dir.join("a.txt")).unwrap();
    assert_eq!(got.file_name().unwrap(), "a copy.txt");
    fs::write(dir.join("a copy.txt"), "x").unwrap();
    let got2 = fileops::unique_copy_name(&dir, &dir.join("a.txt")).unwrap();
    assert_eq!(got2.file_name().unwrap(), "a copy 2.txt");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn position_history_back_and_forward() {
    let dir = unique_dir("nav");
    fs::write(dir.join("a.txt"), "1\n2\n3\n4\n5\n").unwrap();
    fs::write(dir.join("b.txt"), "a\nb\nc\nd\ne\n").unwrap();
    let mut app = app_at(&dir);

    let open_at = |app: &mut App, spec: &str| {
        app.run_action("file.open");
        for c in spec.chars() {
            app.on_key(key(c));
        }
        app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    };
    let here = |app: &App| -> (String, usize) {
        let t = app.editor.active_tab().unwrap();
        let name = t
            .path
            .as_ref()
            .unwrap()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        (name, app.editor.cursor_1based().0)
    };

    open_at(&mut app, "a.txt:3");
    assert_eq!(here(&app), ("a.txt".into(), 3));
    open_at(&mut app, "b.txt:2");
    assert_eq!(here(&app), ("b.txt".into(), 2));

    // Alt+Left goes back to the previous location.
    app.on_key(KeyEvent::new(KeyCode::Left, KeyModifiers::ALT));
    assert_eq!(
        here(&app),
        ("a.txt".into(), 3),
        "Alt+Left → previous position"
    );

    // Alt+Right returns forward.
    app.on_key(KeyEvent::new(KeyCode::Right, KeyModifiers::ALT));
    assert_eq!(here(&app), ("b.txt".into(), 2), "Alt+Right → next position");

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn auto_pairs_brackets_and_deletes_empty_pair() {
    let dir = unique_dir("autopair");
    fs::create_dir_all(&dir).unwrap();
    let mut app = app_at(&dir);

    app.on_key(key('('));
    {
        let t = app.editor.active_tab().unwrap();
        assert_eq!(t.editor.get_content(), "()", "closer auto-inserted");
        assert_eq!(t.editor.get_cursor(), 1, "cursor sits between the pair");
    }
    // Typing the closer steps over the auto-inserted one rather than doubling it.
    app.on_key(key(')'));
    assert_eq!(app.editor.active_tab().unwrap().editor.get_content(), "()");
    // Backspace at the caret-between position deletes both halves.
    app.on_key(key('('));
    app.on_key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE));
    assert_eq!(app.editor.active_tab().unwrap().editor.get_content(), "()");

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn snippet_expands_with_navigable_tabstops() {
    let dir = unique_dir("snippet-tabstops");
    fs::create_dir_all(&dir).unwrap();
    let mut app = app_at(&dir);

    // Open the Snippets picker and choose "Rust function" (index 7).
    app.run_action("tools.snippets");
    for _ in 0..7 {
        app.on_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
    }
    app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));

    {
        let t = app.editor.active_tab().unwrap();
        assert_eq!(t.editor.get_content(), "fn name() -> () {\n    \n}\n");
        // The first tabstop's placeholder ("name") is selected.
        assert_eq!(t.editor.selection_span(), Some((3, 7)));
    }
    // Typing replaces the selected placeholder.
    for c in "foo".chars() {
        app.on_key(key(c));
    }
    assert_eq!(
        app.editor.active_tab().unwrap().editor.get_content(),
        "fn foo() -> () {\n    \n}\n"
    );
    // Tab jumps to the (empty) parameter tabstop, between the parens.
    app.on_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
    assert_eq!(app.editor.active_tab().unwrap().editor.get_cursor(), 7);

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn new_snippet_from_selection_opens_a_prefix_prompt() {
    let dir = unique_dir("snippet-from-selection-prompt");
    fs::create_dir_all(&dir).unwrap();
    let mut app = app_at(&dir);

    buffer_with(&mut app, "console.log(x);\n", 0);
    app.editor
        .active_tab_mut()
        .unwrap()
        .editor
        .set_selection_range(0, 16);
    app.run_action("tools.snippet_new_from_selection");

    let prompt = app.prompt.as_ref().expect("prompt opened");
    assert!(matches!(
        prompt.kind,
        vix::app::PromptKind::SnippetPrefixFromSelection
    ));

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn new_snippet_from_selection_with_no_selection_is_a_no_op() {
    let dir = unique_dir("snippet-from-selection-no-op");
    fs::create_dir_all(&dir).unwrap();
    let mut app = app_at(&dir);

    buffer_with(&mut app, "console.log(x);\n", 0);
    app.status.clear();
    app.run_action("tools.snippet_new_from_selection");

    assert!(app.prompt.is_none(), "no selection means no prompt");
    assert!(!app.status.is_empty(), "reports there was nothing selected");

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn save_snippet_from_selection_with_an_empty_prefix_is_a_no_op() {
    let dir = unique_dir("snippet-from-selection-empty-prefix");
    fs::create_dir_all(&dir).unwrap();
    let mut app = app_at(&dir);

    buffer_with(&mut app, "console.log(x);\n", 0);
    app.editor
        .active_tab_mut()
        .unwrap()
        .editor
        .set_selection_range(0, 16);
    app.run_action("tools.snippet_new_from_selection");
    // Accept the prefix prompt with an empty answer: no real save, so this
    // never touches the real user's config directory (matches
    // `save_theme_as`'s empty-name precedent -- see AGENTS.md).
    app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));

    assert!(app.prompt.is_none(), "the prompt closes either way");

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn detects_image_extensions() {
    use vix::editor::is_image_path;
    assert!(is_image_path(Path::new("photos/a.PNG")));
    assert!(is_image_path(Path::new("x.jpeg")));
    assert!(is_image_path(Path::new("y.webp")));
    assert!(!is_image_path(Path::new("z.rs")));
    assert!(!is_image_path(Path::new("notes.md")));
}

#[test]
fn image_open_without_picker_warns_and_does_not_crash() {
    let dir = unique_dir("img");
    fs::write(dir.join("pic.png"), b"\x89PNG not-really").unwrap();
    let mut app = app_at(&dir); // picker is None (no terminal)
    let before = app.messages.items.len();
    app.open_initial(&dir.join("pic.png"));
    // No image tab opened, but the user is told why, and nothing panicked.
    assert!(app.editor.active_tab().is_none_or(|t| !t.is_image()));
    assert!(app.messages.items.len() > before, "a warning was added");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn scrollbar_drag_scrolls_editor() {
    use vix_input::{MouseButton, MouseEvent, MouseEventKind};
    let dir = unique_dir("scroll");
    let file = dir.join("long.txt");
    let body: String = (1..=200).map(|i| format!("line {i}\n")).collect();
    fs::write(&file, body).unwrap();
    let mut app = app_at(&dir);
    app.open_initial(&file);
    // Rectangles are normally set during render; set them directly here.
    app.layout.editor = Rect::new(0, 0, 80, 20);
    app.layout.scrollbar = Rect::new(80, 0, 1, 20);

    // Press at the bottom of the scrollbar track → jump near the last line.
    app.on_mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 80,
        row: 19,
        modifiers: KeyModifiers::NONE,
    });
    assert!(
        app.editor.cursor_1based().0 > 150,
        "dragging to the bottom scrolls near the end (got line {})",
        app.editor.cursor_1based().0
    );

    // Drag back to the top → jump near the first line.
    app.on_mouse(MouseEvent {
        kind: MouseEventKind::Drag(MouseButton::Left),
        column: 80,
        row: 0,
        modifiers: KeyModifiers::NONE,
    });
    assert_eq!(
        app.editor.cursor_1based().0,
        1,
        "dragging to the top scrolls home"
    );

    fs::remove_dir_all(&dir).ok();
}

// ===========================================================================
// Keyboard shortcuts (global)
// ===========================================================================

#[test]
fn ctrl_n_creates_new_buffer() {
    let mut app = app_at(Path::new("."));
    let before = app.editor.tabs.len();
    app.on_key(ctrl('n'));
    assert_eq!(app.editor.tabs.len(), before + 1);
    assert!(app.editor.active_tab().unwrap().path.is_none());
}

#[test]
fn ctrl_w_closes_active_buffer() {
    let mut app = app_at(Path::new("."));
    app.on_key(ctrl('n'));
    app.on_key(ctrl('n'));
    let before = app.editor.tabs.len();
    app.on_key(ctrl('w'));
    assert_eq!(app.editor.tabs.len(), before - 1);
}

#[test]
fn undo_tree_preserves_a_branch_after_a_new_edit() {
    let mut app = app_at(Path::new("."));
    // Type "A", undo it, then type "B" — the case linear undo would lose.
    type_str(&mut app, "A");
    app.on_key(ctrl('z')); // undo "A" → empty
    type_str(&mut app, "B"); // new branch off the empty root
    assert_eq!(app.editor.active_tab().unwrap().text(), "B");
    // Redo right after the edit does nothing (B is the active tip).
    app.on_key(KeyEvent::new(
        KeyCode::Char('z'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    ));
    assert_eq!(app.editor.active_tab().unwrap().text(), "B");
    // Undo back to the branch point, switch branches, and redo into the OLD "A"
    // branch — proving it survived the new edit.
    app.on_key(ctrl('z')); // undo "B" → empty (branch point)
    assert_eq!(app.editor.active_tab().unwrap().text(), "");
    app.run_action("edit.undo_branch");
    app.on_key(KeyEvent::new(
        KeyCode::Char('z'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    ));
    assert_eq!(
        app.editor.active_tab().unwrap().text(),
        "A",
        "the old branch is still reachable"
    );
}

#[test]
fn ctrl_z_undoes_and_ctrl_shift_z_redoes() {
    let mut app = app_at(Path::new("."));
    for c in "abc".chars() {
        app.on_key(key(c));
    }
    let full = app.editor.active_tab().unwrap().lines()[0].len();
    app.on_key(ctrl('z'));
    let undone = app.editor.active_tab().unwrap().lines()[0].len();
    assert!(undone < full, "Ctrl+Z undoes typing ({undone} < {full})");
    app.on_key(KeyEvent::new(
        KeyCode::Char('z'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    ));
    let redone = app.editor.active_tab().unwrap().lines()[0].len();
    assert!(redone > undone, "Ctrl+Shift+Z redoes ({redone} > {undone})");
}

#[test]
fn editor_cut_removes_selection() {
    let mut app = app_at(Path::new("."));
    for c in "hello".chars() {
        app.on_key(key(c));
    }
    // Select the whole word with Shift+Left (Home is intercepted and ignores
    // Shift), then cut.
    for _ in 0..5 {
        app.on_key(KeyEvent::new(KeyCode::Left, KeyModifiers::SHIFT));
    }
    app.on_key(ctrl('x'));
    assert!(
        app.editor.active_tab().unwrap().text().is_empty(),
        "Ctrl+X cuts the selected text"
    );
}

#[test]
fn delete_key_forward_deletes() {
    let mut app = app_at(Path::new("."));
    for c in "abc".chars() {
        app.on_key(key(c));
    }
    app.on_key(keycode(KeyCode::Home));
    app.on_key(keycode(KeyCode::Delete));
    assert_eq!(
        app.editor.active_tab().unwrap().lines()[0],
        "bc",
        "Delete removes the char ahead"
    );
}

#[test]
fn ctrl_tab_switches_tabs() {
    let mut app = app_at(Path::new("."));
    app.run_action("file.new"); // open a second tab
    let before = app.editor.active;
    app.on_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::CONTROL));
    assert_ne!(app.editor.active, before, "Ctrl+Tab moves to another tab");
}

#[test]
fn ascii_panel_opens_inserts_and_closes() {
    let mut app = app_at(Path::new("."));
    app.run_action("tools.ascii");
    assert!(
        app.info.ascii_panel().is_some(),
        "Tools → ASCII opens the panel"
    );

    // Highlight code 65 ('A') and insert it; the panel stays open.
    app.info.ascii_panel_mut().unwrap().selected = 65;
    app.on_key(keycode(KeyCode::Enter));
    assert!(
        app.info.ascii_panel().is_some(),
        "Enter keeps the panel open"
    );
    assert!(
        app.editor.active_tab().unwrap().lines()[0].contains('A'),
        "the highlighted character is inserted into the editor"
    );

    // Esc closes the panel.
    app.on_key(keycode(KeyCode::Esc));
    assert!(app.info.ascii_panel().is_none(), "Esc closes the panel");
}

#[test]
fn closing_a_dirty_tab_prompts_then_discards() {
    let mut app = app_at(Path::new("."));
    app.on_key(key('x')); // dirties the untitled buffer
    assert!(app.editor.active_tab().unwrap().dirty);
    app.run_action("file.close");
    assert!(app.unsaved.is_some(), "a dirty close prompts to save");
    app.on_key(key('d')); // don't save -> close anyway
    assert!(app.unsaved.is_none(), "the prompt is dismissed");
    assert!(
        !app.editor.active_tab().unwrap().dirty,
        "the buffer was closed (a fresh empty tab remains)"
    );
}

#[test]
fn closing_a_dirty_tab_can_be_cancelled() {
    let mut app = app_at(Path::new("."));
    app.on_key(key('x'));
    app.run_action("file.close");
    assert!(app.unsaved.is_some());
    app.on_key(key('c')); // cancel
    assert!(app.unsaved.is_none());
    assert!(
        app.editor.active_tab().unwrap().dirty,
        "cancelling keeps the unsaved buffer open"
    );
}

#[test]
fn quitting_with_a_dirty_tab_prompts_then_quits_on_discard() {
    let mut app = app_at(Path::new("."));
    app.on_key(key('x'));
    app.run_action("file.quit");
    assert!(app.unsaved.is_some(), "a dirty quit prompts first");
    assert!(
        !app.flags.contains(AppFlags::SHOULD_QUIT),
        "quit is deferred until the tab is resolved"
    );
    app.on_key(key('d')); // discard -> no more dirty tabs -> quit
    assert!(
        app.flags.contains(AppFlags::SHOULD_QUIT),
        "discarding the last dirty tab quits"
    );
}

#[test]
fn unsaved_prompt_save_writes_and_closes() {
    let dir = unique_dir("unsaved_save");
    let file = dir.join("note.txt");
    fs::write(&file, "hello\n").unwrap();
    let mut app = app_at(&dir);
    app.open_initial(&file);
    app.on_key(keycode(KeyCode::End));
    for c in "!!!".chars() {
        app.on_key(key(c));
    }
    assert!(app.editor.active_tab().unwrap().dirty);
    app.run_action("file.close");
    assert!(app.unsaved.is_some());
    app.on_key(key('s')); // save -> writes -> closes
    assert!(app.unsaved.is_none());
    let saved = fs::read_to_string(&file).unwrap();
    assert!(saved.starts_with("hello!!!"), "got: {saved:?}");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn spellcheck_toggle_persists_and_clears_when_off() {
    // Toggling the setting works without a dictionary present (graceful no-op):
    // enabling sets the flag; disabling clears marks and the flag.
    let mut app = app_at(Path::new("."));
    assert!(!app.flags.contains(AppFlags::SPELLCHECK));
    app.run_action("view.spellcheck");
    assert!(
        app.flags.contains(AppFlags::SPELLCHECK),
        "toggle enables spellcheck"
    );
    assert!(
        app.settings.typing.spellcheck,
        "the setting is updated for persistence"
    );
    app.run_action("view.spellcheck");
    assert!(
        !app.flags.contains(AppFlags::SPELLCHECK),
        "toggle disables spellcheck"
    );
    assert!(
        app.editor
            .active_tab()
            .unwrap()
            .editor
            .spell_marks()
            .is_none(),
        "disabling clears the underline marks"
    );
}

#[test]
fn select_more_and_less_extend_selection_by_word() {
    let mut app = app_at(Path::new("."));
    for c in "alpha beta gamma".chars() {
        app.on_key(key(c));
    }
    app.on_key(keycode(KeyCode::Home)); // cursor to column 0

    app.run_action("edit.select_more");
    assert_eq!(
        app.editor
            .active_tab_mut()
            .unwrap()
            .editor
            .get_selection_text()
            .as_deref(),
        Some("alpha"),
    );
    app.run_action("edit.select_more");
    assert_eq!(
        app.editor
            .active_tab_mut()
            .unwrap()
            .editor
            .get_selection_text()
            .as_deref(),
        Some("alpha beta"),
    );
    // Select Less retracts the active end leftward by a word.
    app.run_action("edit.select_less");
    assert_eq!(
        app.editor
            .active_tab_mut()
            .unwrap()
            .editor
            .get_selection_text()
            .as_deref(),
        Some("alpha "),
    );
}

#[test]
fn change_case_transforms_the_selection() {
    let mut app = app_at(Path::new("."));
    for c in "foo bar".chars() {
        app.on_key(key(c));
    }
    app.run_action("edit.select_all");
    app.run_action("edit.case_upper");
    assert_eq!(app.editor.active_tab().unwrap().lines()[0], "FOO BAR");
    // The result stays selected, so the next transform applies to it.
    app.run_action("edit.case_snake");
    assert_eq!(app.editor.active_tab().unwrap().lines()[0], "foo_bar");
    app.run_action("edit.case_pascal");
    assert_eq!(app.editor.active_tab().unwrap().lines()[0], "FooBar");
}

#[test]
fn change_case_without_selection_is_a_noop() {
    let mut app = app_at(Path::new("."));
    for c in "hello".chars() {
        app.on_key(key(c));
    }
    app.run_action("edit.case_upper"); // no selection
    assert_eq!(app.editor.active_tab().unwrap().lines()[0], "hello");
}

#[test]
fn editor_gutter_marks_round_trip() {
    let mut app = app_at(Path::new("."));
    let t = app.editor.active_tab_mut().unwrap();
    t.editor
        .set_gutter_marks(vec![(0, "#3fb950"), (2, "#d29922")]);
    assert_eq!(t.editor.gutter_marks().map(std::vec::Vec::len), Some(2));
    t.editor.clear_gutter_marks();
    assert!(t.editor.gutter_marks().is_none());
}

#[cfg(feature = "git")]
#[test]
fn revert_hunk_restores_committed_text() {
    let dir = unique_dir("reverthunk");
    fs::create_dir_all(&dir).unwrap();
    // Canonicalize so the workspace root and the file share a prefix even when
    // the temp dir lives under a symlink (e.g. macOS /var → /private/var); the
    // diff gutter and revert key the HEAD cache off that shared prefix.
    let dir = dunce::canonicalize(&dir).unwrap();
    init_git_repo(&dir, "Test");
    let run = |args: &[&str]| fixture_git(&dir, args);
    let file = dir.join("a.txt");
    fs::write(&file, "one\ntwo\n").unwrap();
    run(&["add", "."]);
    run(&["commit", "-q", "-m", "init"]);

    let mut app = app_at(&dir);
    app.refresh_git();
    app.open_initial(&file);
    app.on_key(key('X')); // modify line 0: "one" -> "Xone"
    assert_eq!(app.editor.active_tab().unwrap().text(), "Xone\ntwo\n");

    app.run_action("git.revert_hunk");
    assert_eq!(
        app.editor.active_tab().unwrap().text(),
        "one\ntwo\n",
        "the modified hunk is restored to HEAD"
    );
    fs::remove_dir_all(&dir).ok();
}

#[cfg(feature = "git")]
#[test]
fn stage_hunk_stages_only_the_cursor_hunk() {
    let dir = unique_dir("stagehunk");
    fs::create_dir_all(&dir).unwrap();
    let dir = dunce::canonicalize(&dir).unwrap();
    init_git_repo(&dir, "Test");
    let run = |args: &[&str]| fixture_git(&dir, args);
    let file = dir.join("a.txt");
    fs::write(&file, "one\ntwo\nthree\n").unwrap();
    run(&["add", "."]);
    run(&["commit", "-q", "-m", "init"]);

    // Change the first line in the working tree.
    fs::write(&file, "ONE\ntwo\nthree\n").unwrap();
    let mut app = app_at(&dir);
    app.refresh_git();
    app.open_initial(&file);
    app.run_action("git.stage_hunk"); // cursor on line 0

    // The staged (index) version now has the change; HEAD still has "one".
    let staged = fixture_git(&dir, &["show", ":a.txt"]);
    assert_eq!(
        staged, "ONE\ntwo\nthree\n",
        "the hunk is staged into the index"
    );
    fs::remove_dir_all(&dir).ok();
}

#[cfg(feature = "git")]
#[test]
fn unstage_hunk_removes_the_cursor_hunk_from_index() {
    let dir = unique_dir("unstagehunk");
    fs::create_dir_all(&dir).unwrap();
    let dir = dunce::canonicalize(&dir).unwrap();
    init_git_repo(&dir, "Test");
    let run = |args: &[&str]| fixture_git(&dir, args);
    let file = dir.join("a.txt");
    fs::write(&file, "one\ntwo\nthree\n").unwrap();
    run(&["add", "."]);
    run(&["commit", "-q", "-m", "init"]);

    // Change the first line and stage the whole file, then unstage just the hunk.
    fs::write(&file, "ONE\ntwo\nthree\n").unwrap();
    run(&["add", "a.txt"]);
    let mut app = app_at(&dir);
    app.refresh_git();
    app.open_initial(&file);
    app.run_action("git.unstage_hunk"); // cursor on line 0

    // The index now matches HEAD again ("one"); the working tree keeps "ONE".
    let staged = fixture_git(&dir, &["show", ":a.txt"]);
    assert_eq!(
        staged, "one\ntwo\nthree\n",
        "the hunk is removed from the index"
    );
    fs::remove_dir_all(&dir).ok();
}

#[cfg(feature = "git")]
#[test]
fn branch_chooser_switches_branches() {
    let dir = unique_dir("gitbranch");
    fs::create_dir_all(&dir).unwrap();
    init_git_repo(&dir, "Test");
    let run = |args: &[&str]| fixture_git(&dir, args);
    fs::write(dir.join("a.txt"), "hello\n").unwrap();
    run(&["add", "."]);
    run(&["commit", "-q", "-m", "init"]);
    run(&["branch", "feature"]);

    let mut app = app_at(&dir);
    app.refresh_git();
    let start = app.git_branch.clone();
    app.run_action("git.switch_branch");
    let chooser = app.chooser.branch().expect("branch chooser opens");
    let idx = chooser
        .branches
        .iter()
        .position(|b| Some(b) != start.as_ref())
        .unwrap();
    let target = chooser.branches[idx].clone();
    app.chooser.branch_mut().unwrap().selected = idx;
    app.on_key(keycode(KeyCode::Enter));
    app.refresh_git();
    assert_eq!(
        app.git_branch.as_deref(),
        Some(target.as_str()),
        "checked out the chosen branch"
    );
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn spell_suggest_is_a_noop_without_a_dictionary() {
    // With spellcheck off (and no dictionary loaded), Ctrl+; just sets a status
    // and does not open the popup.
    let mut app = app_at(Path::new("."));
    app.run_action("spell.suggest");
    assert!(app.spell_suggest.is_none());
}

#[test]
#[ignore = "needs the untracked ./dictionaries set and the Rust grammar"]
fn spellcheck_underlines_a_misspelling_in_a_comment() {
    let dir = unique_dir("spell");
    let file = dir.join("a.rs");
    fs::write(&file, "// helllo wrld\nfn main() {}\n").unwrap();
    let mut app = app_at(&dir);
    app.open_initial(&file);
    app.run_action("view.spellcheck");
    app.refresh_spellcheck();
    let marks = app
        .editor
        .active_tab()
        .unwrap()
        .editor
        .spell_marks()
        .cloned()
        .unwrap_or_default();
    assert!(
        !marks.is_empty(),
        "misspelled words in the comment are underlined"
    );
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn outline_panel_lists_symbols_and_jumps() {
    let dir = unique_dir("outline");
    let file = dir.join("a.rs");
    fs::write(&file, "fn alpha() {}\n\nstruct Beta;\n\nfn gamma() {}\n").unwrap();
    let mut app = app_at(&dir);
    app.open_initial(&file);

    app.run_action("nav.outline");
    let o = app.outline.as_ref().expect("outline opens");
    assert_eq!(o.len(), 3, "alpha, Beta, gamma");

    // Jump to the last symbol (fn gamma, line 5).
    app.on_key(keycode(KeyCode::End));
    app.on_key(keycode(KeyCode::Enter));
    assert!(app.outline.is_none(), "panel closes after a jump");
    assert_eq!(app.editor.cursor_1based().0, 5, "cursor jumps to fn gamma");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn reopening_the_dashboard_while_open_is_idempotent() {
    // Re-invoking the action while the dashboard is already open must not spawn
    // another batch of metric threads / `du` scans. Observable proxy: a resolved
    // metric is preserved rather than reset by a fresh (re)compute.
    let dir = unique_dir("dashboard-idem");
    fs::write(dir.join("a.txt"), "x\n").unwrap();
    fs::write(dir.join("b.txt"), "y\n").unwrap();
    let mut app = app_at(&dir);

    app.run_action("tools.dashboard");
    wait_until(
        &mut app,
        App::poll_dashboard,
        |a| a.dashboard.as_ref().is_some_and(|d| d.file_count.is_some()),
        std::time::Duration::from_secs(10),
    );
    assert_eq!(app.dashboard.as_ref().unwrap().file_count, Some(2));

    // Second invocation while still open: the resolved count must survive (a
    // missing guard would replace the dashboard with a fresh, unresolved one).
    app.run_action("tools.dashboard");
    assert!(app.dashboard.is_some());
    assert_eq!(
        app.dashboard.as_ref().unwrap().file_count,
        Some(2),
        "reopening while open must not reset the in-flight computation"
    );
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn system_info_panel_opens_inserts_and_closes() {
    let mut app = app_at(Path::new("."));
    app.run_action("tools.system_info");
    assert!(
        app.info.system_info().is_some(),
        "Tools → System Information opens the panel"
    );

    // Highlight the first row that has an insertable value, then insert it.
    let idx = app
        .info
        .system_info()
        .unwrap()
        .rows
        .iter()
        .position(|r| !r.value.is_empty())
        .expect("the snapshot has at least one value row");
    let value = app.info.system_info().unwrap().rows[idx].value.clone();
    app.info.system_info_mut().unwrap().select_index(idx);
    app.on_key(keycode(KeyCode::Enter));
    assert!(
        app.info.system_info().is_some(),
        "Enter keeps the panel open"
    );
    assert!(
        app.editor.active_tab().unwrap().lines()[0].contains(&value),
        "the highlighted value is inserted into the editor"
    );

    app.on_key(keycode(KeyCode::Esc));
    assert!(app.info.system_info().is_none(), "Esc closes the panel");
}

#[test]
#[cfg(feature = "tasks")]
fn test_panel_toggles_and_parser_builds_results() {
    let mut app = app_at(Path::new("."));
    assert!(!app.visible.contains(vix::app::Visible::TEST_PANEL));
    app.run_action("tools.test_panel");
    assert!(
        app.visible.contains(vix::app::Visible::TEST_PANEL),
        "Toggle Test Panel shows it"
    );

    // The parser turns runner output into a pass/fail list (used by the panel).
    let results = vix::test_runner::parse("test a::ok ... ok\ntest a::bad ... FAILED\n");
    assert_eq!(vix::test_runner::tally(&results), (1, 1, 0));
}

#[test]
#[cfg(all(feature = "tasks", unix))]
fn test_panel_keyboard_path_from_failed_row_to_source_rerun_and_output() {
    // T818, end to end through the real command pipeline: a pytest-style run
    // with a failure, then Next Failed Test → source → Show Test Output →
    // Rerun Selected Test, all from actions (menu, palette or a binding).
    let dir = unique_dir("t818-test-panel");
    fs::create_dir_all(dir.join("tests")).unwrap();
    fs::write(
        dir.join("tests/test_x.py"),
        "import os\n\n\ndef test_bad():\n    assert 1 == 2\n",
    )
    .unwrap();
    fs::write(
        dir.join("out.txt"),
        "tests/test_x.py::test_ok PASSED [ 50%]\n\
         tests/test_x.py::test_bad FAILED [100%]\n\
         ____ test_bad ____\n\
         tests/test_x.py:5: AssertionError\n",
    )
    .unwrap();
    let mut app = app_at(&dir);
    app.settings.test_command = "cat out.txt; exit 1".to_string();
    app.run_action("tools.test");
    wait_until(
        &mut app,
        App::poll_command,
        |a| !a.command_running(),
        std::time::Duration::from_secs(10),
    );
    assert_eq!(
        app.status,
        t!("status.tests_done", pass = 1, fail = 1, ignore = 0).to_string()
    );

    app.run_action("tools.test_next_failure");
    let tab = app.editor.active_tab().unwrap();
    assert!(
        tab.path.as_ref().unwrap().ends_with("tests/test_x.py"),
        "the failed row opens its source"
    );
    assert_eq!(app.editor.cursor_line(), 4, "at the line pytest reported");

    app.run_action("tools.test_output");
    assert!(app.editor.active_tab().unwrap().read_only);
    assert_eq!(app.editor.cursor_line(), 2, "at the failure's section");

    app.run_action("tools.test_rerun");
    assert_eq!(
        app.status,
        t!("status.tests_rerunning", name = "tests/test_x.py::test_bad").to_string()
    );
    wait_until(
        &mut app,
        App::poll_command,
        |a| !a.command_running(),
        std::time::Duration::from_secs(60),
    );
    let out = app.bottom_dock.lines.join("\n");
    assert!(
        out.contains("python -m pytest -v tests/test_x.py::test_bad"),
        "only that case of only that file is rerun: {out}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[cfg(feature = "dap")]
fn debug_breakpoints_toggle_on_the_cursor_line() {
    let dir = unique_dir("breakpoints");
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("main.rs");
    fs::write(
        &file,
        "fn main() {\n    let x = 1;\n    println!(\"{x}\");\n}\n",
    )
    .unwrap();
    let mut app = app_at(&dir);
    app.open_initial(&file);

    app.run_action("cursor_down"); // line 2
    app.run_action("run.toggle_breakpoint");
    assert_eq!(
        app.active_breakpoints(),
        vec![2],
        "breakpoint set on line 2"
    );

    app.run_action("cursor_down"); // line 3
    app.run_action("run.toggle_breakpoint");
    assert_eq!(app.active_breakpoints(), vec![2, 3]);

    // Toggling again clears it.
    app.run_action("run.toggle_breakpoint");
    assert_eq!(app.active_breakpoints(), vec![2]);

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn outline_sidebar_lists_symbols_and_follows_toggle() {
    let dir = unique_dir("outline-dock");
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("lib.rs");
    fs::write(&file, "fn alpha() {}\nfn beta() {}\nstruct Gamma;\n").unwrap();
    let mut app = app_at(&dir);
    app.open_initial(&file);

    // Off by default.
    app.refresh_outline_dock();
    assert!(app.outline_dock.is_none());

    // Toggling on builds the symbol list for the active buffer.
    app.run_action("view.outline_dock");
    app.refresh_outline_dock();
    let o = app.outline_dock.as_ref().expect("outline dock populated");
    assert!(o.entries.iter().any(|e| e.name == "alpha"));
    assert!(o.entries.iter().any(|e| e.name == "Gamma"));

    // Toggling off clears it.
    app.run_action("view.outline_dock");
    assert!(app.outline_dock.is_none());

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn click_dropdown_item_runs_its_action() {
    let mut app = app_at(Path::new("."));
    app.layout.menu = Rect::new(0, 0, 100, 1);
    app.on_mouse(click(2, 0)); // open the Vix menu (index 0)
    assert_eq!(app.menu.open, Some(0));
    // The dropdown rect is normally set during render; compute and set it.
    let dd = vix::ui::menu_dropdown_rect(
        app.menu.defs(),
        Rect::new(0, 0, 100, 40),
        app.layout.menu,
        0,
    );
    app.layout.menu_dropdown = dd;
    // The first Vix item is "About Vix" → opens its dialog.
    app.on_mouse(click(dd.x + 2, dd.y + 1));
    assert!(app.menu.open.is_none(), "running an item closes the menu");
    assert!(app.dialog.is_some(), "clicking About opens its dialog");
}

#[test]
fn click_editor_focuses_it() {
    let mut app = app_at(Path::new("."));
    app.layout.editor = Rect::new(0, 0, 80, 24);
    app.focus = Focus::Explorer;
    app.on_mouse(click(5, 3));
    assert_eq!(app.focus, Focus::Editor, "clicking the editor focuses it");
}

#[test]
fn drag_messages_left_edge_resizes_right_dock() {
    let mut app = app_at(Path::new("."));
    app.visible.set(vix::app::Visible::MESSAGES, true);
    app.layout.menu = Rect::new(0, 0, 100, 1);
    app.layout.messages = Rect::new(68, 0, 32, 24); // left border at column 68
    let before = app.settings.messages_width;
    app.on_mouse(click(68, 0)); // grab the left edge
    app.on_mouse(mouse(MouseEventKind::Drag(MouseButton::Left), 55, 0)); // drag left → wider
    assert!(
        app.settings.messages_width > before,
        "dragging left widens the dock"
    );
    app.on_mouse(mouse(MouseEventKind::Up(MouseButton::Left), 55, 0));
}

#[test]
fn click_closes_plain_dialog() {
    let mut app = app_at(Path::new("."));
    app.run_action("vix.about"); // plain (no text field)
    assert!(app.dialog.is_some());
    app.on_mouse(click(0, 0));
    assert!(app.dialog.is_none(), "a click acts as the Ok button");
}

#[test]
fn click_dock_toggle_icons() {
    let mut app = app_at(Path::new("."));
    app.layout.menu = Rect::new(0, 0, 100, 1);
    let (left, right) = vix::ui::dock_toggle_cols(app.layout.menu);
    let explorer_before = app.visible.contains(vix::app::Visible::EXPLORER);
    app.on_mouse(click(left, 0));
    assert_ne!(
        app.visible.contains(vix::app::Visible::EXPLORER),
        explorer_before,
        "left dock icon toggles the explorer"
    );
    let messages_before = app.visible.contains(vix::app::Visible::MESSAGES);
    app.on_mouse(click(right, 0));
    assert_ne!(
        app.visible.contains(vix::app::Visible::MESSAGES),
        messages_before,
        "right dock icon toggles the messages"
    );
}

#[test]
fn typing_brackets_auto_pairs_and_steps_over() {
    let mut app = app_at(Path::new("."));
    app.on_key(key('('));
    {
        let t = app.editor.active_tab().unwrap();
        assert_eq!(t.text(), "()", "opener inserts the matching closer");
        assert_eq!(t.editor.get_cursor(), 1, "cursor sits between the pair");
    }
    // Typing the closer steps over the auto-inserted one (no doubling).
    app.on_key(key(')'));
    {
        let t = app.editor.active_tab().unwrap();
        assert_eq!(t.text(), "()");
        assert_eq!(t.editor.get_cursor(), 2);
    }
}

#[test]
fn auto_pair_wraps_a_selection() {
    let mut app = app_at(Path::new("."));
    for c in "abc".chars() {
        app.on_key(key(c));
    }
    app.on_key(ctrl('a')); // select all
    app.on_key(key('('));
    let t = app.editor.active_tab().unwrap();
    assert_eq!(t.text(), "(abc)", "typing an opener wraps the selection");
}

#[test]
fn split_panes_open_focus_and_close() {
    let mut app = app_at(Path::new("."));
    app.run_action("file.new"); // a second tab, so the panes differ
    assert!(!app.editor.is_split());

    app.run_action("view.split_vertical");
    assert!(app.editor.is_split(), "Split Vertical splits the editor");
    let tabs = app.editor.split_layout(Rect::new(0, 0, 80, 24));
    assert_eq!(tabs.len(), 2, "two panes");
    assert_ne!(
        tabs[0].tab, tabs[1].tab,
        "the two panes show different tabs"
    );

    let before = app.editor.active;
    app.run_action("view.focus_other_pane");
    assert_ne!(
        app.editor.active, before,
        "focusing the other pane swaps the active tab"
    );

    // A second split makes a 2x2-style grid (three panes here).
    app.run_action("view.split_horizontal");
    assert_eq!(
        app.editor.split_layout(Rect::new(0, 0, 80, 24)).len(),
        3,
        "nested split adds a pane"
    );

    app.run_action("view.unsplit");
    app.run_action("view.unsplit");
    assert!(!app.editor.is_split(), "unsplitting back to one pane");
}

/// Regression test for the run-command deadlock: a child that closes its stdout
/// but keeps running must still be cancellable. The reader thread reaps the
/// child with non-blocking `try_wait` (releasing the shared lock between polls),
/// so a `kill()` from another thread — the shape of `cancel_command` — acquires
/// the lock and terminates the child promptly instead of blocking forever behind
/// a `lock().wait()`.
///
/// The assertion is on *how the child died*, not on how long anything took: a
/// cancelled child is killed by a signal, while one that outlived a blocked
/// cancel exits normally when its `sleep` ends. An earlier version judged that
/// with a 20-second stopwatch and flaked on a loaded machine — and it flaked for
/// a reason worth keeping in mind: its reader took the lock *inside the `match`
/// scrutinee*, so the guard lived to the end of the `match` and was held across
/// the sleep. That is not what `run_command` does, so the test was modelling a
/// lock discipline the code does not have, and measuring lock starvation (8+
/// seconds, sometimes never) instead of the deadlock it meant to catch. The
/// reader below mirrors the real statement structure; the remaining timeout is
/// only a guard against a true deadlock, which is infinite rather than slow.
#[test]
#[cfg(unix)]
fn running_command_cancel_is_not_blocked_by_a_detached_child() {
    use std::os::unix::process::ExitStatusExt;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    // Close stdout immediately, then sleep: EOF reaches the reader while the
    // process is still alive — exactly the case a blocking `wait()` deadlocks on.
    let mut child = std::process::Command::new("sh")
        .arg("-c")
        .arg("exec 1>&-; sleep 30")
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("spawn sh");
    let stdout = child.stdout.take().unwrap();
    let child = Arc::new(Mutex::new(child));

    // Reader thread mirrors run_command: drain stdout, then poll try_wait. It
    // hands back the status it reaped, which is what the test judges.
    let reader_child = Arc::clone(&child);
    let reader = std::thread::spawn(move || {
        use std::io::{BufRead, BufReader};
        for _ in BufReader::new(stdout).lines().map_while(Result::ok) {}
        loop {
            // Bind the result to its own statement, exactly as `run_command`
            // does: the `MutexGuard` is a temporary of *this* statement, so it
            // is dropped here rather than living to the end of a `match` — that
            // is what frees the lock between polls and lets a cancel in.
            let status = reader_child
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .try_wait();
            match status {
                Ok(Some(status)) => return Some(status),
                // An unexpected wait error: stop polling, with nothing to report.
                Err(_) => return None,
                Ok(None) => std::thread::sleep(Duration::from_millis(25)),
            }
        }
    });

    std::thread::sleep(Duration::from_millis(200)); // let the reader reach reaping

    // Run the cancel (lock + kill) on its own thread and wait for it via a
    // channel. The generous timeout only separates "returned" from "deadlocked
    // forever" — the old bug blocked until `sleep 30` exited, which this would
    // still wait out, and the exit-status assertion below is what catches it.
    let cancel_child = Arc::clone(&child);
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = cancel_child
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .kill();
        let _ = done_tx.send(());
    });
    assert!(
        done_rx.recv_timeout(Duration::from_mins(2)).is_ok(),
        "cancel never returned — blocked behind the reader's lock"
    );

    let status = reader.join().unwrap().expect("the child was reaped");
    assert!(
        status.signal().is_some(),
        "the child exited on its own ({status:?}) instead of being killed by the \
         cancel — the cancel was blocked until `sleep 30` finished"
    );
}

#[test]
fn command_key_drives_the_control_bindings_on_macos() {
    let mut app = app_at(Path::new("."));
    let cmd = |c: char| KeyEvent::new(KeyCode::Char(c), KeyModifiers::SUPER);

    app.on_key(cmd('f'));
    if !cfg!(target_os = "macos") {
        assert!(
            app.search.is_none(),
            "off macOS the Super modifier is left alone"
        );
        return;
    }
    assert!(app.search.is_some(), "Cmd+F opens Find, like Ctrl+F");
    app.on_key(esc());

    // The rest of the chord survives the fold: Cmd+Z undoes, Cmd+Shift+Z redoes.
    buffer_with(&mut app, "", 0);
    type_str(&mut app, "abc");
    app.on_key(cmd('z'));
    assert_eq!(app.editor.active_tab().unwrap().text(), "ab");
    app.on_key(KeyEvent::new(
        KeyCode::Char('z'),
        KeyModifiers::SUPER | KeyModifiers::SHIFT,
    ));
    assert_eq!(app.editor.active_tab().unwrap().text(), "abc");
}

#[test]
fn bracketed_paste_is_one_edit_and_undoes_in_one_step() {
    let mut app = app_at(Path::new("."));
    buffer_with(&mut app, "", 0);

    // A pasted block lands verbatim: no auto-pairing, and no auto-indent
    // cascade re-indenting each line after a newline (what happened when the
    // terminal delivered a paste as individual key events).
    app.on_paste("fn f() {\n    let s = \"hi\";\n}\n");
    assert_eq!(
        app.editor.active_tab().unwrap().text(),
        "fn f() {\n    let s = \"hi\";\n}\n"
    );

    // And it is a single undo step, not one per character.
    app.run_action("edit.undo");
    assert_eq!(
        app.editor.active_tab().unwrap().text(),
        "",
        "undo removes the whole paste"
    );

    // A paste replaces the selection, like pasting the clipboard does.
    buffer_with(&mut app, "keep me", 0);
    app.run_action("edit.select_all");
    app.on_paste("replaced");
    assert_eq!(app.editor.active_tab().unwrap().text(), "replaced");
}

#[test]
fn bracketed_paste_goes_to_the_overlay_taking_keys() {
    let mut app = app_at(Path::new("."));
    buffer_with(&mut app, "", 0);

    // With the command palette open the text belongs to its input, not to the
    // buffer behind it.
    app.run_action("tools.palette");
    assert!(app.palette.is_some(), "palette is open");
    app.on_paste("needle");
    assert!(
        app.palette.as_ref().unwrap().query().contains("needle"),
        "the palette got the pasted text"
    );
    assert_eq!(
        app.editor.active_tab().unwrap().text(),
        "",
        "the buffer is untouched"
    );
    app.on_key(esc());

    // Same for the find bar.
    app.run_action("edit.find");
    app.on_paste("term");
    assert!(app.search.is_some(), "find bar is open");
    assert_eq!(
        app.editor.active_tab().unwrap().text(),
        "",
        "the buffer is untouched"
    );
    app.on_key(esc());

    // Nothing layered over the editor: the paste lands in the buffer again.
    app.on_paste("into the buffer");
    assert_eq!(app.editor.active_tab().unwrap().text(), "into the buffer");
}

#[test]
fn tests_copy_and_paste_through_the_in_memory_clipboard() {
    // Regression guard: the platform clipboard is opt-in (only `main` calls
    // `use_system`), so a test run cannot overwrite what the developer copied.
    // A keymap test used to cut a scratch line onto the real macOS pasteboard.
    assert!(
        !vix::clipboard::is_system(),
        "tests must not touch the system clipboard"
    );

    // Copy and paste still round-trip — through the in-memory clipboard.
    let mut app = app_at(Path::new("."));
    buffer_with(&mut app, "hello", 0);
    app.run_action("edit.select_all");
    app.run_action("edit.copy");
    app.run_action("escape"); // drop the selection so the paste appends
    app.run_action("edit.go_last");
    app.run_action("edit.paste");
    assert_eq!(app.editor.active_tab().unwrap().text(), "hellohello");
}

#[test]
fn shared_ctrl_backtab_switches_to_the_previous_tab() {
    let mut app = app_at(Path::new("."));
    app.run_action("file.new");
    app.run_action("file.new");
    let active = app.editor.active;
    app.on_key(KeyEvent::new(KeyCode::BackTab, KeyModifiers::CONTROL));
    assert_ne!(
        app.editor.active, active,
        "Ctrl+BackTab switches to the previous tab"
    );
    app.on_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::CONTROL));
    assert_eq!(
        app.editor.active, active,
        "Ctrl+Tab switches back to the next tab"
    );
}

#[test]
fn key_override_of_an_unbound_token_does_not_report_a_shadow() {
    let mut app = app_at(Path::new("."));
    let before = app.messages.items.len();
    app.apply_key_overrides(vec![vix_keybindings::Override {
        key_token: "C-j".to_string(),
        action_id: "file.new".to_string(),
        source: vix_keybindings::Source::User,
    }]);
    // Apple's built-in table has no Ctrl+J binding, so nothing is shadowed.
    assert_eq!(
        app.messages.items.len(),
        before,
        "no shadow (or conflict) to report for a single, unbound override"
    );
    let tabs_before = app.editor.tabs.len();
    app.on_key(KeyEvent::new(KeyCode::Char('j'), KeyModifiers::CONTROL));
    assert_eq!(app.editor.tabs.len(), tabs_before + 1, "the override ran");
}

#[test]
fn two_key_overrides_on_the_same_token_are_both_rejected() {
    let mut app = app_at(Path::new("."));
    app.apply_key_overrides(vec![
        vix_keybindings::Override {
            key_token: "C-j".to_string(),
            action_id: "file.new".to_string(),
            source: vix_keybindings::Source::User,
        },
        vix_keybindings::Override {
            key_token: "C-j".to_string(),
            action_id: "file.close".to_string(),
            source: vix_keybindings::Source::Script("demo".to_string()),
        },
    ]);
    assert!(
        app.messages
            .items
            .iter()
            .any(|m| matches!(m.level, vix::messages::Level::Error)),
        "a token claimed twice is reported as an error"
    );
    // Neither override applies -- Ctrl+J is simply unbound on Apple, so
    // the key is left unclaimed (no tab created or closed).
    let tabs_before = app.editor.tabs.len();
    app.on_key(KeyEvent::new(KeyCode::Char('j'), KeyModifiers::CONTROL));
    assert_eq!(
        app.editor.tabs.len(),
        tabs_before,
        "a rejected conflict runs neither action"
    );
}

#[test]
fn wrap_fills_the_cursor_paragraph_or_the_selection() {
    let settings = {
        let mut s = Settings::default();
        s.wrap_column = 10;
        s
    };
    let mut app = app_with(settings);

    // No selection: only the paragraph holding the cursor is refilled.
    buffer_with(&mut app, "one two three four\n\nleave me alone\n", 0);
    app.run_action("edit.wrap");
    assert_eq!(
        app.editor.active_tab().unwrap().text(),
        "one two\nthree four\n\nleave me alone\n"
    );

    // Already wrapped → no-op, with a status note.
    app.status.clear();
    app.run_action("edit.wrap");
    assert_eq!(
        app.editor.active_tab().unwrap().text(),
        "one two\nthree four\n\nleave me alone\n"
    );
    assert!(!app.status.is_empty(), "reports there was nothing to wrap");

    // With a selection, the selected text is what gets wrapped.
    buffer_with(&mut app, "aa bb cc dd ee\nkeep\n", 0);
    app.editor
        .active_tab_mut()
        .unwrap()
        .editor
        .set_selection_range(0, 14);
    app.run_action("edit.wrap");
    assert_eq!(
        app.editor.active_tab().unwrap().text(),
        "aa bb cc\ndd ee\nkeep\n"
    );
}

#[test]
fn wrap_uses_the_wrap_column_setting() {
    // The same paragraph wraps differently at 20 columns than at the default 80.
    let text = "alpha beta gamma delta epsilon\n";
    let mut wide = app_with(Settings::default());
    buffer_with(&mut wide, text, 0);
    wide.run_action("edit.wrap");
    assert_eq!(
        wide.editor.active_tab().unwrap().text(),
        text,
        "already inside the default 80-column wrap"
    );

    let mut narrow = app_with({
        let mut s = Settings::default();
        s.wrap_column = 20;
        s
    });
    buffer_with(&mut narrow, text, 0);
    narrow.run_action("edit.wrap");
    assert_eq!(
        narrow.editor.active_tab().unwrap().text(),
        "alpha beta gamma\ndelta epsilon\n"
    );
}

#[test]
fn welcome_dialog_shows_on_the_first_launch_only() {
    // Two launches against one config file in a temp dir, so the user's real
    // config is never touched.
    let dir = unique_dir("welcome");
    let config = dir.join("config.toml");
    fs::remove_file(&config).ok();

    // First launch: no config file yet, so the dialog is enabled and opens.
    let first = Settings::load_from(&config);
    assert!(
        first.startup.show_welcome_dialog,
        "a fresh config starts with the welcome dialog enabled"
    );
    let mut app = App::new(dir.clone(), first).with_settings_path(&config);
    app.layout.editor = Rect::new(0, 0, 80, 24);
    app.maybe_show_welcome();
    assert!(
        app.welcome.is_some(),
        "the welcome dialog opens on the first launch"
    );
    assert!(
        !app.settings.startup.show_welcome_dialog,
        "showing it turns the setting off"
    );

    // Quit: dismiss the dialog and drop the app. Nothing is saved on the way
    // out — the setting was already written to disk when the dialog appeared.
    app.on_key(keycode(KeyCode::Esc));
    assert!(app.welcome.is_none(), "Esc closes the welcome dialog");
    drop(app);

    // Second launch: the saved config now has the dialog turned off.
    let second = Settings::load_from(&config);
    assert!(
        !second.startup.show_welcome_dialog,
        "the first show persisted show_welcome_dialog = false"
    );
    let mut app = App::new(dir.clone(), second).with_settings_path(&config);
    app.layout.editor = Rect::new(0, 0, 80, 24);
    app.maybe_show_welcome();
    assert!(
        app.welcome.is_none(),
        "no welcome dialog on the second launch"
    );

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn open_stdin_buffer_loads_the_exact_piped_content() {
    // T208's `vix -`: no header line injected, unlike the plain New Scratch
    // Buffer action - the caller may want to save or otherwise act on
    // precisely what it piped in.
    let mut app = app_at(Path::new("."));
    app.open_stdin_buffer("piped\ncontent\n");
    let tab = app.editor.active_tab().unwrap();
    assert_eq!(tab.text(), "piped\ncontent\n");
    assert!(tab.path.is_none(), "unsaved, like any other new buffer");
}

#[test]
fn open_diff_files_compares_two_files_directly() {
    // T208's `--diff OLD NEW`: independent of any open buffer, unlike
    // Tools -> Compare With File...
    let dir = unique_dir("cli-diff");
    let old = dir.join("old.txt");
    let new = dir.join("new.txt");
    fs::write(&old, "one\ntwo\nthree\n").unwrap();
    fs::write(&new, "one\nTWO\nthree\n").unwrap();
    let mut app = app_at(&dir);
    app.open_diff_files(&old, &new);
    let view = app.diff_view.as_ref().expect("diff overlay opened");
    assert!(view.title.contains("old.txt"));
    assert!(view.title.contains("new.txt"));
    assert!(!view.lines.is_empty(), "one line differs");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn open_diff_files_reports_identical_files_without_opening_the_overlay() {
    let dir = unique_dir("cli-diff-same");
    let old = dir.join("old.txt");
    let new = dir.join("new.txt");
    fs::write(&old, "same\n").unwrap();
    fs::write(&new, "same\n").unwrap();
    let mut app = app_at(&dir);
    app.open_diff_files(&old, &new);
    assert!(app.diff_view.is_none());
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn open_diff_files_reports_a_missing_file_without_panicking() {
    let dir = unique_dir("cli-diff-missing");
    let old = dir.join("missing.txt");
    let new = dir.join("new.txt");
    fs::write(&new, "here\n").unwrap();
    let mut app = app_at(&dir);
    app.open_diff_files(&old, &new);
    assert!(
        app.diff_view.is_none(),
        "should not open an overlay for a failed read"
    );
    fs::remove_dir_all(&dir).ok();
}

/// T575 regression (found by the chaos monkey): popups sized with `clamp(30, width)`
/// and an editor scroll step that subtracted from a tiny width panicked in a
/// terminal narrower or shorter than they assumed. Every size from 1x1 up must
/// draw, with a long line in the buffer and a menu open.
#[test]
fn tiny_terminals_draw_without_panicking() {
    use ratatui::{Terminal, backend::TestBackend};
    let mut app = app_at(Path::new("."));
    type_str(&mut app, &"long line ".repeat(30));
    app.on_key(alt(KeyCode::Char('f')));
    for width in [1u16, 2, 5, 9, 17, 29, 41] {
        for height in [1u16, 2, 3, 7, 11] {
            let mut term = Terminal::new(TestBackend::new(width, height)).unwrap();
            term.draw(|f| vix::ui::draw(&mut app, f)).unwrap();
            // Typing and moving re-scroll against the new, tiny view.
            type_str(&mut app, "xy");
            app.on_key(keycode(KeyCode::End));
            app.on_key(keycode(KeyCode::Down));
            term.draw(|f| vix::ui::draw(&mut app, f)).unwrap();
        }
    }
}

/// T575 regression: the AI chat panel was sized with `clamp(30, width)`, which
/// panics when the terminal is narrower than 30 columns.
#[test]
#[cfg(feature = "ai")]
fn ai_panel_draws_in_a_tiny_terminal() {
    use ratatui::{Terminal, backend::TestBackend};
    let mut app = app_at(Path::new("."));
    app.run_action("ai.chat");
    for (w, h) in [(1u16, 1u16), (10, 4), (29, 7), (31, 9)] {
        let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
        term.draw(|f| vix::ui::draw(&mut app, f)).unwrap();
    }
}

/// Count the heavy scroll-bar marker glyphs (`┃`) in a rendered frame.
fn count_scrollbar_markers(app: &mut App) -> usize {
    use ratatui::{Terminal, backend::TestBackend};
    let mut term = Terminal::new(TestBackend::new(100, 30)).unwrap();
    term.draw(|f| vix::ui::draw(app, f)).unwrap();
    let buffer = term.backend().buffer();
    (0..buffer.area.height)
        .flat_map(|y| (0..buffer.area.width).map(move |x| (x, y)))
        .filter(|&(x, y)| buffer[(x, y)].symbol() == "┃")
        .count()
}

/// T578: gutter marks (git changes, coverage) show on the scroll bar track, and
/// `show_scrollbar_markers = false` removes them.
#[test]
fn scrollbar_marks_gutter_changes_unless_disabled() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, &"line\n".repeat(120));
    assert_eq!(count_scrollbar_markers(&mut app), 0, "no marks, no markers");

    app.editor
        .active_tab_mut()
        .unwrap()
        .editor
        .set_gutter_marks(vec![(10, "#00ff00"), (90, "#ff0000")]);
    assert_eq!(count_scrollbar_markers(&mut app), 2);

    app.settings.scrollbar.show_scrollbar_markers = false;
    assert_eq!(count_scrollbar_markers(&mut app), 0);
}

/// T571: a file over the size limit asks before opening; yes opens it, no leaves
/// everything as it was.
#[test]
fn a_file_over_the_size_limit_asks_before_opening() {
    use vix::app::ConfirmKind;
    let dir = unique_dir("t571-large");
    let path = dir.join("big.txt");
    std::fs::write(&path, "x".repeat(500)).unwrap();
    let mut app = app_at(&dir);
    app.editor.max_text_bytes = 100;

    app.open_initial(&path);
    let confirm = app.confirm.as_ref().expect("a confirmation, not an error");
    assert_eq!(confirm.kind, ConfirmKind::OpenLarge);
    assert!(
        app.editor.tabs.iter().all(|t| t.path.is_none()),
        "not opened yet"
    );

    app.on_key(key('n'));
    assert!(app.confirm.is_none());
    assert!(app.editor.tabs.iter().all(|t| t.path.is_none()), "declined");

    app.open_initial(&path);
    app.on_key(key('y'));
    assert!(app.confirm.is_none());
    assert_eq!(app.editor.active_tab().unwrap().text().len(), 500);
}

/// T571: a binary file offers the byte editor, which writes the bytes back
/// exactly (a text buffer would turn the invalid UTF-8 into U+FFFD).
#[test]
fn a_binary_file_opens_in_the_byte_editor_and_saves_byte_for_byte() {
    use vix::app::ConfirmKind;
    let dir = unique_dir("t571-binary");
    let path = dir.join("blob.bin");
    let original: Vec<u8> = vec![0, 159, 146, 150, 255, 0, 1, 2];
    std::fs::write(&path, &original).unwrap();
    let mut app = app_at(&dir);

    app.open_initial(&path);
    assert_eq!(
        app.confirm.as_ref().map(|c| c.kind),
        Some(ConfirmKind::OpenBinary)
    );
    app.on_key(key('y'));
    let hex = app.edit.edit_bytes().expect("the byte editor opened");
    assert_eq!(hex.to_bytes(), original.as_slice());

    // Save without changing anything: the file must be identical.
    app.on_key(ctrl('s'));
    assert_eq!(std::fs::read(&path).unwrap(), original);
}

/// T564: `mirror_layout = "on"` swaps the docks and the editor's scroll bar to
/// the opposite sides.
#[test]
fn mirrored_layout_swaps_docks_and_scrollbar() {
    use ratatui::{Terminal, backend::TestBackend};
    let draw = |app: &mut App| {
        let mut term = Terminal::new(TestBackend::new(120, 30)).unwrap();
        term.draw(|f| vix::ui::draw(app, f)).unwrap();
    };
    let mut app = app_at(Path::new("."));
    app.settings.mirror_layout = "off".into();
    draw(&mut app);
    let (ex, ed, sb) = (app.layout.explorer, app.layout.editor, app.layout.scrollbar);
    assert!(ex.x < ed.x && sb.x > ed.x, "left-to-right baseline");

    app.settings.mirror_layout = "on".into();
    draw(&mut app);
    let (ex, ed, sb) = (app.layout.explorer, app.layout.editor, app.layout.scrollbar);
    assert!(ex.x > ed.x, "explorer moves to the right");
    assert!(sb.x < ed.x, "scroll bar moves to the left");
}

/// T564: a mirrored layout puts the menu titles right to left (first menu
/// rightmost), the dock toggles at the left edge, and clicks still land.
#[test]
fn mirrored_menu_bar_hit_tests_follow_the_drawing() {
    use ratatui::{Terminal, backend::TestBackend};
    let mut app = app_at(Path::new("."));
    app.settings.mirror_layout = "on".into();
    let mut term = Terminal::new(TestBackend::new(120, 30)).unwrap();
    term.draw(|f| vix::ui::draw(&mut app, f)).unwrap();
    let bar = app.layout.menu;

    let first = vix::ui::menu_title_x(app.menu.defs(), bar, 0, true);
    let second = vix::ui::menu_title_x(app.menu.defs(), bar, 1, true);
    assert!(first > second, "first menu is rightmost");
    assert_eq!(
        first + vix::ui::menu_title_width(app.menu.defs(), 0),
        bar.x + bar.width
    );

    // The first title's text is really drawn there (leading pad, then a letter).
    let cell = term.backend().buffer()[(first + 1, bar.y)]
        .symbol()
        .to_string();
    assert_ne!(
        cell.trim(),
        "",
        "a title glyph is drawn at the computed column"
    );

    // A click on the first title opens it, and the dropdown's right edge lines up
    // with the title's right edge.
    app.on_mouse(click(first + 1, bar.y));
    assert_eq!(app.menu.open, Some(0));
    term.draw(|f| vix::ui::draw(&mut app, f)).unwrap();
    let dd = app.layout.menu_dropdown;
    assert_eq!(
        dd.x + dd.width,
        first + vix::ui::menu_title_width(app.menu.defs(), 0)
    );
    app.on_mouse(click(second + 1, bar.y));
    assert_eq!(app.menu.open, Some(1), "the second title is hit-tested too");

    let (explorer_col, messages_col) = vix::ui::dock_toggle_cols_for(bar, true);
    assert!(
        messages_col < explorer_col && explorer_col < 10,
        "toggles hug the left edge"
    );
}

/// T564: with a mirrored layout the explorer's entries are right-aligned, and
/// clicking an entry still selects it (row-based hit-testing).
#[test]
fn mirrored_explorer_right_aligns_entries() {
    use ratatui::{Terminal, backend::TestBackend};
    let dir = unique_dir("t564-explorer");
    std::fs::write(dir.join("alpha.txt"), "x").unwrap();
    let mut app = app_at(&dir);
    let mut term = Terminal::new(TestBackend::new(120, 30)).unwrap();
    let last_text_col = |app: &mut App, term: &mut Terminal<TestBackend>| -> u16 {
        term.draw(|f| vix::ui::draw(app, f)).unwrap();
        let ex = app.layout.explorer;
        let buf = term.backend().buffer();
        let row = (ex.y + 1..ex.bottom())
            .find(|&y| {
                (ex.x + 1..ex.right() - 1)
                    .map(|x| buf[(x, y)].symbol().to_string())
                    .collect::<String>()
                    .contains("alpha")
            })
            .expect("alpha.txt is listed");
        (ex.x + 1..ex.right() - 1)
            .rev()
            .find(|&x| buf[(x, row)].symbol() != " ")
            .unwrap()
            - ex.x
    };
    app.settings.mirror_layout = "off".into();
    let left = last_text_col(&mut app, &mut term);
    app.settings.mirror_layout = "on".into();
    let right = last_text_col(&mut app, &mut term);
    assert!(right > left + 5, "entry moved right: {left} -> {right}");
}

/// T564: a mirrored layout swaps the status bar's segments (cursor position at
/// the left edge) and right-aligns the tab strip, and clicking a tab still
/// activates it.
#[test]
fn mirrored_status_bar_and_tabs_follow_the_drawing() {
    use ratatui::{Terminal, backend::TestBackend};
    let mut app = app_at(Path::new("."));
    app.editor.new_tab_with_content("one");
    app.editor.new_tab_with_content("two");
    let mut term = Terminal::new(TestBackend::new(120, 30)).unwrap();
    let find = |term: &Terminal<TestBackend>, y: u16, needle: &str| -> Option<usize> {
        let buf = term.backend().buffer();
        let row: String = (0..buf.area.width)
            .map(|x| buf[(x, y)].symbol().to_string())
            .collect();
        row.find(needle)
    };
    let status_y = 29;
    app.settings.mirror_layout = "off".into();
    term.draw(|f| vix::ui::draw(&mut app, f)).unwrap();
    let ln_plain = find(&term, status_y, "Ln ").expect("status shows Ln");
    app.settings.mirror_layout = "on".into();
    term.draw(|f| vix::ui::draw(&mut app, f)).unwrap();
    let ln_mirrored = find(&term, status_y, "Ln ").expect("status shows Ln");
    assert!(
        ln_mirrored + 40 < ln_plain,
        "Ln moved left: {ln_plain} -> {ln_mirrored}"
    );
    // Click the first tab's title where it was drawn.
    let tabs_y = app.layout.tabs.y;
    let x0 = vix::ui::tabs_origin(&app, app.layout.tabs);
    assert!(x0 > 40, "tab strip is right-aligned (origin {x0})");
    app.editor.active = 2;
    app.on_mouse(click(x0, tabs_y));
    assert_eq!(app.editor.active, 0, "clicking the first tab activates it");
}

/// T564: a keyboard-only dialog's text is right-aligned when mirrored.
#[test]
fn mirrored_confirm_dialog_right_aligns_its_text() {
    use ratatui::{Terminal, backend::TestBackend};
    let mut app = app_at(Path::new("."));
    app.confirm = Some(vix::app::Confirm {
        message: "Delete everything?".into(),
        paths: Vec::new(),
        kind: vix::app::ConfirmKind::Delete,
    });
    let mut term = Terminal::new(TestBackend::new(100, 30)).unwrap();
    let col = |app: &mut App, term: &mut Terminal<TestBackend>| -> usize {
        term.draw(|f| vix::ui::draw(app, f)).unwrap();
        let buf = term.backend().buffer();
        (0..buf.area.height)
            .find_map(|y| {
                let row: String = (0..buf.area.width)
                    .map(|x| buf[(x, y)].symbol().to_string())
                    .collect();
                row.find("Delete everything?")
            })
            .expect("dialog text is drawn")
    };
    app.settings.mirror_layout = "off".into();
    let left = col(&mut app, &mut term);
    app.settings.mirror_layout = "on".into();
    let right = col(&mut app, &mut term);
    assert!(right > left, "text moved right: {left} -> {right}");
}

/// T564: in a mirrored layout the find box's button rectangles follow the
/// right-aligned drawing, so clicking a drawn toggle still flips that option.
#[test]
fn mirrored_find_box_buttons_follow_the_drawing() {
    use ratatui::{Terminal, backend::TestBackend};
    let mut app = app_at(Path::new("."));
    app.run_action("edit.find");
    let mut term = Terminal::new(TestBackend::new(120, 30)).unwrap();
    app.settings.mirror_layout = "on".into();
    term.draw(|f| vix::ui::draw(&mut app, f)).unwrap();
    let mirrored = app.layout.search_case;
    let buf = term.backend().buffer();
    assert_ne!(
        buf[(mirrored.x, mirrored.y)].symbol(),
        " ",
        "the recorded rect starts on the drawn button"
    );
    let before = format!("{:?}", app.search.as_ref().unwrap().flags);
    app.on_mouse(click(mirrored.x, mirrored.y));
    let after = format!("{:?}", app.search.as_ref().unwrap().flags);
    assert_ne!(before, after, "clicking the drawn Case button toggled it");
}

/// T564: the calculator's Run/Insert hit rects follow the mirrored drawing and
/// cover the drawn button text.
#[test]
fn mirrored_calculator_buttons_follow_the_drawing() {
    use ratatui::{Terminal, backend::TestBackend};
    let mut app = app_at(Path::new("."));
    app.calculator = Some(vix::calculator_tool::Calculator::new());
    let mut term = Terminal::new(TestBackend::new(120, 30)).unwrap();
    app.settings.mirror_layout = "off".into();
    term.draw(|f| vix::ui::draw(&mut app, f)).unwrap();
    let plain = app.layout.calculator_rects[1];
    app.settings.mirror_layout = "on".into();
    term.draw(|f| vix::ui::draw(&mut app, f)).unwrap();
    let run = app.layout.calculator_rects[1];
    assert!(run.x > plain.x, "Run moved: {plain:?} -> {run:?}");
    let buf = term.backend().buffer();
    assert_eq!(
        buf[(run.x, run.y)].symbol(),
        "[",
        "rect starts on the button"
    );
}

/// Open `action`'s command prompt, type `cmd`, and press Enter (T659).
#[cfg(all(unix, feature = "tasks"))]
fn pipe_through(app: &mut App, action: &str, cmd: &str) {
    app.run_action(action);
    assert!(app.prompt.is_some(), "{action} opens a command prompt");
    for c in cmd.chars() {
        app.on_key(key(c));
    }
    app.on_key(keycode(KeyCode::Enter));
    assert!(app.prompt.is_none(), "Enter runs and closes the prompt");
}

#[test]
#[cfg(all(unix, feature = "tasks"))]
fn pipe_selection_replaces_the_buffer_with_sort_output() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "pear\napple\nfig\n");
    pipe_through(&mut app, "edit.pipe_selection", "sort");
    assert_eq!(
        app.editor.active_tab().unwrap().text(),
        "apple\nfig\npear\n"
    );
    // One undo step restores the original text.
    app.run_action("edit.undo");
    assert_eq!(
        app.editor.active_tab().unwrap().text(),
        "pear\napple\nfig\n"
    );
}

#[test]
#[cfg(all(unix, feature = "tasks"))]
fn pipe_selection_replaces_only_the_selection() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "hello");
    app.on_key(ctrl('a'));
    pipe_through(&mut app, "edit.pipe_selection", "tr a-z A-Z");
    // `tr` keeps the input's lack of a trailing newline.
    assert_eq!(app.editor.active_tab().unwrap().text(), "HELLO");
}

#[test]
#[cfg(all(unix, feature = "tasks"))]
fn pipe_selection_keeps_crlf() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "x\ny\n");
    app.run_action("edit.eol_crlf");
    pipe_through(&mut app, "edit.pipe_selection", "tr a-z A-Z");
    assert_eq!(app.editor.active_tab().unwrap().text(), "X\r\nY\r\n");
}

#[test]
#[cfg(all(unix, feature = "tasks"))]
fn pipe_selection_failure_leaves_buffer_and_shows_stderr() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "keep me\n");
    pipe_through(
        &mut app,
        "edit.pipe_selection",
        "echo pipe-oops >&2; exit 3",
    );
    assert_eq!(app.editor.active_tab().unwrap().text(), "keep me\n");
    assert!(app.visible.contains(vix::app::Visible::BOTTOM_DOCK));
    let out = app.bottom_dock.lines.join("\n");
    assert!(out.contains("pipe-oops"), "stderr in the dock: {out:?}");
}

#[test]
#[cfg(all(unix, feature = "tasks"))]
fn insert_command_output_inserts_at_cursor() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "abc");
    pipe_through(&mut app, "edit.insert_command_output", "tr a-z A-Z");
    assert_eq!(app.editor.active_tab().unwrap().text(), "abcABC");
}

#[test]
#[cfg(all(unix, feature = "tasks"))]
fn run_command_after_a_cancelled_pipe_prompt_does_not_pipe() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "keep\n");
    app.run_action("edit.pipe_selection");
    app.on_key(keycode(KeyCode::Esc));
    // Replace a pipe prompt without cancelling it, too.
    app.run_action("edit.pipe_selection");
    pipe_through(&mut app, "tools.run_command", "echo not-piped");
    assert_eq!(app.editor.active_tab().unwrap().text(), "keep\n");
}

/// T661: a legacy-encoded file opens editable in its own encoding, shows it in
/// the status bar's info, and File → Save / Reopen with Encoding convert it.
#[test]
fn encoding_choosers_convert_and_reopen() {
    let dir = unique_dir("encodings");
    let path = dir.join("latin.txt");
    fs::write(&path, b"caf\xe9\n").unwrap();
    let mut app = app_at(&dir);
    app.open_initial(&path);
    let tab = app.editor.active_tab().unwrap();
    assert_eq!(tab.text(), "café\n");
    assert!(!tab.read_only, "a lossless legacy decode stays editable");
    assert_eq!(tab.encoding.to_string(), "windows-1252");

    // Save with Encoding → UTF-8 (the chooser starts on windows-1252, row 4).
    app.run_action("file.save_with_encoding");
    assert_eq!(app.chooser.encoding().unwrap().selected, 4);
    for _ in 0..4 {
        app.on_key(keycode(KeyCode::Up));
    }
    app.on_key(keycode(KeyCode::Enter));
    assert!(app.chooser.encoding().is_none());
    assert_eq!(fs::read(&path).unwrap(), "café\n".as_bytes());

    // Reopen with Encoding → windows-1252 shows the UTF-8 bytes as mojibake.
    app.run_action("file.reopen_with_encoding");
    for _ in 0..4 {
        app.on_key(keycode(KeyCode::Down));
    }
    app.on_key(keycode(KeyCode::Enter));
    assert_eq!(app.editor.active_tab().unwrap().text(), "cafÃ©\n");
    fs::remove_dir_all(&dir).ok();
}

/// T661: a character the file's encoding can't hold fails the save with a
/// message naming it, and the file on disk is untouched.
#[test]
fn saving_an_unmappable_character_is_refused() {
    let dir = unique_dir("unmappable");
    let path = dir.join("latin.txt");
    fs::write(&path, b"caf\xe9\n").unwrap();
    let mut app = app_at(&dir);
    app.open_initial(&path);
    type_str(&mut app, "\u{2603}");
    app.run_action("file.save");
    assert_eq!(fs::read(&path).unwrap(), b"caf\xe9\n");
    let last = app.messages.items.last().expect("an error was reported");
    assert!(last.text.contains("U+2603"), "{}", last.text);
    assert!(app.editor.active_tab().unwrap().dirty);
    fs::remove_dir_all(&dir).ok();
}

// ---- T622: multi-cursor depth through the App.

#[test]
fn select_regex_in_selection_prompts_and_selects_each_match() {
    let mut app = app_at(Path::new("."));
    buffer_with(&mut app, "let a1 = b22 + c3;", 0);
    app.run_action("edit.select_regex_in_selection");
    assert!(
        app.prompt
            .as_ref()
            .is_some_and(|p| p.kind == PromptKind::SelectRegexInSelection),
        "the pattern prompt opens"
    );
    type_str(&mut app, "[0-9]+");
    app.on_key(keycode(KeyCode::Enter));
    let mut sels = app.editor.active_tab().unwrap().editor.caret_selections();
    sels.sort_unstable();
    assert_eq!(
        sels,
        vec![(5, 6), (10, 12), (16, 17)],
        "one caret per number"
    );
    app.on_key(key('N'));
    assert_eq!(app.editor.active_tab().unwrap().text(), "let aN = bN + cN;");
}

#[test]
fn select_regex_in_selection_with_a_bad_pattern_changes_nothing() {
    let mut app = app_at(Path::new("."));
    buffer_with(&mut app, "abc", 1);
    app.run_action("edit.select_regex_in_selection");
    type_str(&mut app, "(");
    app.on_key(keycode(KeyCode::Enter));
    assert_eq!(app.editor.active_tab().unwrap().editor.caret_count(), 1);
}

#[test]
fn split_selection_into_lines_then_type_edits_each_line() {
    let mut app = app_at(Path::new("."));
    buffer_with(&mut app, "one\ntwo\nthree", 0);
    app.run_action("edit.select_all");
    app.run_action("edit.split_selection_into_lines");
    app.on_key(keycode(KeyCode::End));
    app.on_key(key(';'));
    assert_eq!(
        app.editor.active_tab().unwrap().text(),
        "one;\ntwo;\nthree;",
        "End and typing apply at every line's caret"
    );
    app.on_key(keycode(KeyCode::Home));
    app.on_key(key('-'));
    assert_eq!(
        app.editor.active_tab().unwrap().text(),
        "-one;\n-two;\n-three;"
    );
}

#[test]
fn multi_caret_edit_undoes_in_one_step() {
    let mut app = app_at(Path::new("."));
    buffer_with(&mut app, "aa\nbb\ncc", 0);
    app.run_action("spawn_multi_cursor_down");
    app.run_action("spawn_multi_cursor_down");
    app.on_key(key('X'));
    assert_eq!(app.editor.active_tab().unwrap().text(), "Xaa\nXbb\nXcc");
    app.run_action("edit.undo");
    assert_eq!(app.editor.active_tab().unwrap().text(), "aa\nbb\ncc");
    assert_eq!(app.editor.active_tab().unwrap().editor.caret_count(), 1);
}

#[test]
fn bracketed_paste_distributes_lines_across_carets() {
    let mut app = app_at(Path::new("."));
    buffer_with(&mut app, "a\nb\nc", 1);
    app.run_action("spawn_multi_cursor_down");
    app.run_action("spawn_multi_cursor_down");
    app.on_paste("1\n2\n3");
    assert_eq!(app.editor.active_tab().unwrap().text(), "a1\nb2\nc3");
}

#[test]
fn a_vim_modeline_sets_the_indent_on_open() {
    let dir = unique_dir("modeline-indent");
    let file = dir.join("m.py");
    fs::write(&file, "# vim: set et sw=2:\nx\n").unwrap();
    let mut app = app_at(&dir);
    app.open_initial(&file);
    app.on_key(keycode(KeyCode::Tab));
    assert!(
        app.editor.active_tab().unwrap().lines()[0].starts_with("  #"),
        "sw=2 et indents with two spaces: {:?}",
        app.editor.active_tab().unwrap().lines()[0]
    );
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn an_emacs_modeline_wins_over_the_indent_setting() {
    let dir = unique_dir("modeline-tabs");
    let file = dir.join("m.c");
    fs::write(&file, "/* -*- indent-tabs-mode: t -*- */\nint x;\n").unwrap();
    let mut app = app_at(&dir);
    app.settings.indent_style = "spaces".to_string();
    app.open_initial(&file);
    app.on_key(keycode(KeyCode::Tab));
    assert!(
        app.editor.active_tab().unwrap().lines()[0].starts_with("\t/*"),
        "indent-tabs-mode: t indents with a tab"
    );
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_noeol_modeline_keeps_the_file_without_a_final_newline() {
    let dir = unique_dir("modeline-noeol");
    let file = dir.join("n.txt");
    fs::write(&file, "x\n# vim: set noeol:").unwrap();
    let mut app = app_at(&dir);
    app.settings.save.ensure_final_newline = true;
    app.open_initial(&file);
    app.on_key(key('y'));
    app.run_action("file.save");
    assert_eq!(fs::read_to_string(&file).unwrap(), "yx\n# vim: set noeol:");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn modeline_lines_zero_ignores_modelines() {
    let dir = unique_dir("modeline-off");
    let file = dir.join("o.txt");
    fs::write(&file, "x\n# vim: set noeol:").unwrap();
    let mut app = app_at(&dir);
    app.settings.save.ensure_final_newline = true;
    app.settings.typing.modeline_lines = 0;
    app.open_initial(&file);
    app.on_key(key('y'));
    app.run_action("file.save");
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "yx\n# vim: set noeol:\n"
    );
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn prose_files_open_soft_wrapped_and_code_does_not() {
    let dir = unique_dir("prose-wrap");
    for name in ["a.md", "b.org", "c.rs"] {
        fs::write(dir.join(name), "x\n").unwrap();
    }
    let wrapped = |app: &App| app.editor.active_tab().unwrap().editor.soft_wrap_enabled();
    let mut app = app_at(&dir);
    app.open_initial(&dir.join("a.md"));
    assert!(wrapped(&app), "Markdown wraps");
    app.open_initial(&dir.join("b.org"));
    assert!(wrapped(&app), "Org wraps");
    app.open_initial(&dir.join("c.rs"));
    assert!(!wrapped(&app), "code keeps the soft_wrap setting (off)");

    let mut app = app_at(&dir);
    app.settings.prose.prose_soft_wrap = false;
    app.open_initial(&dir.join("a.md"));
    assert!(
        !wrapped(&app),
        "prose_soft_wrap = false leaves prose unwrapped"
    );
    fs::remove_dir_all(&dir).ok();
}

/// A narrow terminal keeps the status message on screen: the path shortens
/// (or goes) before the message is cut.
#[test]
fn a_narrow_status_bar_still_shows_the_message() {
    let dir = unique_dir("narrow-status");
    let deep = dir.join("some/deeply/nested/folder");
    fs::create_dir_all(&deep).unwrap();
    let file = deep.join("long_file_name.rs");
    fs::write(&file, "fn main() {}\n").unwrap();
    let mut app = app_at(&dir);
    app.open_initial(&file);
    app.status = "Saved".into();
    for width in [120, 60, 44] {
        let screen = draw_frame(&mut app, width, 20);
        let status_row = screen
            .lines()
            .rev()
            .find(|l| l.contains("Ln "))
            .unwrap_or_default();
        assert!(
            status_row.contains("Saved"),
            "width {width}: {status_row:?}"
        );
    }
    fs::remove_dir_all(&dir).ok();
}

/// Every static insert/draw snippet action puts something into an empty buffer.
#[test]
fn every_insert_and_draw_snippet_inserts_text() {
    for id in [
        "tools.draw.arrow_down",
        "tools.draw.arrow_left",
        "tools.draw.arrow_right",
        "tools.draw.arrow_up",
        "tools.draw.color_box",
        "tools.draw.dashed_h",
        "tools.draw.dashed_v",
        "tools.draw.document",
        "tools.draw.flow",
        "tools.draw.line_h",
        "tools.draw.line_v",
        "tools.draw.point",
        "tools.draw.rectangle",
        "tools.draw.rounded",
        "tools.draw.storage",
        "tools.insert.block.center",
        "tools.insert.block.comment",
        "tools.insert.block.quote",
        "tools.insert.block.verse",
        "tools.insert.datetime.epoch",
        "tools.insert.datetime.iso8601",
        "tools.insert.datetime.rfc3339",
        "tools.insert.html.headline1",
        "tools.insert.html.headline2",
        "tools.insert.html.headline3",
        "tools.insert.html.link",
        "tools.insert.html.list",
        "tools.insert.html.table",
        "tools.insert.latex.bold",
        "tools.insert.latex.center",
        "tools.insert.latex.deadline",
        "tools.insert.latex.drawer",
        "tools.insert.latex.headline",
        "tools.insert.latex.italic",
        "tools.insert.latex.link",
        "tools.insert.latex.quote",
        "tools.insert.latex.scheduled",
        "tools.insert.latex.subheadline",
        "tools.insert.latex.table",
        "tools.insert.latex.time_range",
        "tools.insert.latex.timestamp_repeater",
        "tools.insert.latex.timestamp",
        "tools.insert.latex.underline",
        "tools.insert.latex.verse",
        "tools.insert.lorem.paragraph",
        "tools.insert.lorem.sentence",
        "tools.insert.lorem.words",
        "tools.insert.markdown.headline1",
        "tools.insert.markdown.headline2",
        "tools.insert.markdown.headline3",
        "tools.insert.markdown.link",
        "tools.insert.markdown.list",
        "tools.insert.markdown.table",
        "tools.insert.markdown.todos",
        "tools.insert.marker.bold",
        "tools.insert.marker.code",
        "tools.insert.marker.italic",
        "tools.insert.marker.strikethrough",
        "tools.insert.marker.tag",
        "tools.insert.marker.underline",
        "tools.insert.marker.verbatim",
        "tools.insert.org.author",
        "tools.insert.org.check_list",
        "tools.insert.org.deadline",
        "tools.insert.org.done",
        "tools.insert.org.drawer",
        "tools.insert.org.headline",
        "tools.insert.org.image",
        "tools.insert.org.link",
        "tools.insert.org.list",
        "tools.insert.org.ordered_list",
        "tools.insert.org.properties",
        "tools.insert.org.scheduled",
        "tools.insert.org.subheadline",
        "tools.insert.org.table",
        "tools.insert.org.time_range",
        "tools.insert.org.timestamp_repeater",
        "tools.insert.org.timestamp",
        "tools.insert.org.title",
        "tools.insert.org.todo",
        "tools.insert.sql.alter_role",
        "tools.insert.sql.create_extension",
        "tools.insert.sql.create_function",
        "tools.insert.sql.create_table",
        "tools.insert.sql.create_user",
        "tools.insert.sql.grant_create",
        "tools.insert.sql.grant_usage",
    ] {
        let mut app = app_at(Path::new("."));
        app.run_action(id);
        assert!(
            !app.editor.active_tab().unwrap().text().is_empty(),
            "{id} inserted nothing"
        );
    }
}

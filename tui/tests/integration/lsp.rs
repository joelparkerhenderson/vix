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

#[cfg(feature = "lsp")]
use crate::app::info_panel::InfoSlot;
use crate::integration::common::*;

#[test]
#[cfg(feature = "lsp")]
fn diagnostics_panel_empty_reports_none() {
    let mut app = app_at(Path::new("."));
    app.run_action("lsp.diagnostics");
    assert!(
        app.workspace_search.is_none(),
        "no panel without diagnostics"
    );
    assert!(
        app.status.to_lowercase().contains("diagnostic"),
        "status: {}",
        app.status
    );
}

#[test]
fn menu_hover_shows_help_tooltip() {
    use ratatui::{Terminal, backend::TestBackend};
    let mut app = app_at(Path::new("."));
    // Open the File menu and highlight its first item (New).
    let file = vix::menu::menus()
        .iter()
        .position(|m| m.name == "menu.file")
        .expect("file menu");
    app.menu.open_index(file);
    app.menu.highlight_item(0);
    // The expected tooltip text is the item's own help — content-independent.
    let expected = vix::menu::menus()[file].items[0]
        .help()
        .expect("file.new item has help text");
    let prefix: String = expected.chars().take(20).collect();
    let mut term = Terminal::new(TestBackend::new(120, 30)).unwrap();
    term.draw(|f| vix::ui::draw(&mut app, f)).unwrap();
    let screen: String = term
        .backend()
        .buffer()
        .content()
        .iter()
        .map(ratatui::buffer::Cell::symbol)
        .collect();
    assert!(
        screen.contains(&prefix),
        "the highlighted item's help tooltip is rendered (expected prefix {prefix:?})"
    );
}

#[test]
fn lsp_navigation_actions_report_inactive_without_server() {
    // With no language server attached, the LSP nav actions are no-ops that
    // report inactivity rather than panicking.
    for action in [
        "nav.goto_implementation",
        "nav.goto_type_definition",
        "lsp.references",
        "lsp.format",
        "lsp.document_symbols",
        "lsp.workspace_symbols",
        "lsp.signature_help",
        "lsp.rename",
        "lsp.code_action",
        "lsp.expand_selection",
        "lsp.shrink_selection",
        "lsp.highlight",
        "lsp.linked_edit",
        "lsp.code_lens",
        "lsp.call_hierarchy",
        "lsp.call_hierarchy_outgoing",
        "lsp.type_hierarchy_supertypes",
        "lsp.type_hierarchy_subtypes",
    ] {
        let mut app = app_at(Path::new("."));
        type_str(&mut app, "fn main() {}\n");
        app.run_action(action);
        assert!(app.workspace_search.is_none(), "{action} opened no panel");
        assert!(
            app.code_actions.is_none(),
            "{action} opened no code-action menu"
        );
        assert!(app.choice_list.is_none(), "{action} opened no choice list");
        assert!(
            app.prompt.is_none(),
            "{action} opened no prompt without a server"
        );
    }
}

#[test]
#[cfg(feature = "lsp")]
fn open_link_without_a_link_says_so() {
    // T621: with no language server there are no links; the action reports
    // that rather than doing nothing silently.
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "https://example.com\n");
    app.run_action("lsp.open_link");
    assert!(
        app.status.contains(&*t!("status.link_none")),
        "status: {}",
        app.status
    );
}

#[test]
fn goto_definition_single_jumps() {
    let dir = unique_dir("gotodef");
    fs::write(dir.join("lib.rs"), "fn target() {}\n").unwrap();
    fs::write(dir.join("main.rs"), "target()\n").unwrap();
    let mut app = app_at(&dir);
    app.open_initial(&dir.join("main.rs")); // cursor at offset 0 → on "target"

    app.on_key(KeyEvent::new(KeyCode::F(12), KeyModifiers::NONE));
    let tab = app.editor.active_tab().unwrap();
    assert!(
        tab.path.as_ref().unwrap().ends_with("lib.rs"),
        "jumped to the definition file"
    );
    assert_eq!(app.editor.cursor_1based().0, 1);
    assert!(
        app.workspace_search.is_none(),
        "single match jumps directly"
    );
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn goto_definition_multiple_opens_panel() {
    let dir = unique_dir("gotodef2");
    fs::write(dir.join("a.rs"), "fn dup() {}\n").unwrap();
    fs::write(dir.join("b.rs"), "fn dup() {}\n").unwrap();
    let mut app = app_at(&dir);
    app.open_initial(&dir.join("a.rs"));
    app.editor.goto(1, Some(4), Rect::new(0, 0, 80, 24)); // cursor on "dup"

    app.on_key(KeyEvent::new(KeyCode::F(12), KeyModifiers::NONE));
    let ps = app.workspace_search.as_ref().expect("panel of candidates");
    assert!(ps.flags.contains(WorkspaceFlags::STATIC_RESULTS));
    assert_eq!(ps.hits.len(), 2, "two definitions of dup");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn hover_moves_menu_dropdown_selection() {
    let mut app = app_at(Path::new("."));
    app.layout.menu = Rect::new(0, 0, 100, 1);
    app.on_mouse(click(2, 0)); // open the Vix menu (index 0)
    assert_eq!(app.menu.open, Some(0));
    let dd = vix::ui::menu_dropdown_rect(
        app.menu.defs(),
        Rect::new(0, 0, 100, 40),
        app.layout.menu,
        0,
    );
    app.layout.menu_dropdown = dd;

    // Hover (no button) over the third item; the highlight follows the pointer
    // without committing or closing.
    app.on_mouse(mouse(MouseEventKind::Moved, dd.x + 2, dd.y + 1 + 2));
    assert_eq!(
        app.menu.item,
        Some(2),
        "hover highlights the item under the pointer"
    );
    assert!(app.menu.is_open(), "hover must not commit or close");
    // Move back up to the first item.
    app.on_mouse(mouse(MouseEventKind::Moved, dd.x + 2, dd.y + 1));
    assert_eq!(app.menu.item, Some(0));
}

#[test]
fn hover_switches_open_top_menu() {
    let mut app = app_at(Path::new("."));
    app.layout.menu = Rect::new(0, 0, 100, 1);
    app.on_mouse(click(2, 0)); // open Vix (index 0)
    assert_eq!(app.menu.open, Some(0));
    // Hover the File menu name (index 1); the open menu follows the pointer.
    let file_col = top_menu_col(&app, 1);
    app.on_mouse(mouse(MouseEventKind::Moved, file_col, 0));
    assert_eq!(
        app.menu.open,
        Some(1),
        "hovering another name switches menus"
    );
}

#[test]
fn hover_over_pane_does_not_steal_focus() {
    let mut app = app_at(Path::new("."));
    app.layout.editor = Rect::new(0, 0, 80, 24);
    app.focus = Focus::Explorer;
    // With no menu open, plain motion must be ignored everywhere.
    app.on_mouse(mouse(MouseEventKind::Moved, 10, 5));
    assert_eq!(
        app.focus,
        Focus::Explorer,
        "plain hover must not change focus"
    );
}

/// T732: View → LSP Status opens a live panel over every configured server
/// (here one whose command cannot start, so it reads Failed with a spawn
/// error); Up/Down stay in bounds, `r` retries the spawn, Esc closes.
#[test]
#[cfg(feature = "lsp")]
fn lsp_status_panel_lists_servers_and_closes() {
    use ratatui::{Terminal, backend::TestBackend};
    use vix::lsp::{Lsp, ServerError, ServerState};
    use vix::settings::LspServer;
    let mut app = app_at(Path::new("."));
    let ghost = LspServer {
        language_id: "ghost".into(),
        extensions: vec!["gh".into()],
        command: vec!["vix-no-such-language-server-t732".into()],
    };
    let mut other = ghost.clone();
    other.language_id = "other".into();
    other.extensions = vec!["ot".into()];
    app.lsp = Lsp::new(true, vec![ghost, other], &[PathBuf::from("/proj")]);
    app.lsp.did_open(Path::new("/proj/a.gh"), "x");

    app.run_action("lsp.status");
    assert!(app.info.lsp_status().is_some(), "the panel opens");
    let statuses = app.lsp.statuses();
    assert_eq!(statuses.len(), 2);
    assert_eq!(statuses[0].state, ServerState::Failed);
    assert_eq!(statuses[0].last_error, Some(ServerError::SpawnFailed));
    assert_eq!(statuses[1].state, ServerState::NotStarted);

    let mut term = Terminal::new(TestBackend::new(100, 40)).unwrap();
    term.draw(|f| vix::ui::draw(&mut app, f)).unwrap();
    let screen: String = term
        .backend()
        .buffer()
        .content()
        .iter()
        .map(ratatui::buffer::Cell::symbol)
        .collect();
    assert!(screen.contains("ghost") && screen.contains("other"));
    assert!(screen.contains("vix-no-such-language-server-t732"));

    app.on_key(keycode(KeyCode::Down));
    app.on_key(keycode(KeyCode::Down));
    assert_eq!(app.info.lsp_status().unwrap().selected, 1, "clamped");
    app.on_key(keycode(KeyCode::Up));
    app.on_key(keycode(KeyCode::Up));
    assert_eq!(app.info.lsp_status().unwrap().selected, 0, "clamped");
    app.on_key(key('r'));
    assert!(
        app.info.lsp_status().is_some(),
        "restart keeps the panel open"
    );
    assert_eq!(app.lsp.statuses()[0].state, ServerState::Failed);
    app.on_key(esc());
    assert!(app.info.lsp_status().is_none(), "Esc closes");
}

/// T620: a mock language server for call and type hierarchy. `argv[1]` is a
/// tag the server stamps into every item it prepares (`data`) and into the
/// paths of its results (`file:///<tag>/...`). It has no subtypes.
#[cfg(feature = "lsp")]
const MOCK_HIERARCHY_SERVER: &str = r"
import sys, json

TAG = sys.argv[1]

def read_msg():
    headers = {}
    while True:
        line = sys.stdin.buffer.readline()
        if not line:
            return None
        line = line.decode('ascii').strip()
        if line == '':
            break
        k, _, v = line.partition(':')
        headers[k.strip().lower()] = v.strip()
    n = int(headers.get('content-length', '0'))
    return json.loads(sys.stdin.buffer.read(n))

def send(obj):
    data = json.dumps(obj).encode('utf-8')
    sys.stdout.buffer.write(b'Content-Length: %d\r\n\r\n' % len(data))
    sys.stdout.buffer.write(data)
    sys.stdout.buffer.flush()

def rng(line, ch):
    return {'start': {'line': line, 'character': ch}, 'end': {'line': line, 'character': ch + 1}}

def item(name, uri, line):
    return {'name': name, 'kind': 12, 'uri': uri, 'data': TAG,
            'range': rng(line, 0), 'selectionRange': rng(line, 3)}

def at(name):
    return 'file:///%s/%s.rs' % (TAG, name)

while True:
    msg = read_msg()
    if msg is None:
        break
    method = msg.get('method')
    mid = msg.get('id')
    params = msg.get('params') or {}
    if method == 'initialize':
        send({'jsonrpc': '2.0', 'id': mid, 'result': {'capabilities': {
            'positionEncoding': 'utf-16', 'callHierarchyProvider': True,
            'typeHierarchyProvider': True}}})
    elif method in ('textDocument/prepareCallHierarchy', 'textDocument/prepareTypeHierarchy'):
        uri = params['textDocument']['uri']
        send({'jsonrpc': '2.0', 'id': mid, 'result': [item('f', uri, 0)]})
    elif method == 'callHierarchy/incomingCalls':
        send({'jsonrpc': '2.0', 'id': mid, 'result': [
            {'from': item('caller', at('caller'), 5), 'fromRanges': [rng(6, 2)]}]})
    elif method == 'callHierarchy/outgoingCalls':
        send({'jsonrpc': '2.0', 'id': mid, 'result': [
            {'to': item('callee', at('callee'), 3), 'fromRanges': [rng(1, 4)]}]})
    elif method == 'typeHierarchy/supertypes':
        send({'jsonrpc': '2.0', 'id': mid, 'result': [item('Base', at('base'), 7)]})
    elif method == 'typeHierarchy/subtypes':
        send({'jsonrpc': '2.0', 'id': mid, 'result': []})
    elif method == 'shutdown':
        send({'jsonrpc': '2.0', 'id': mid, 'result': None})
    elif method == 'exit':
        break
";

/// The open result list's title and the paths of its hits.
#[cfg(feature = "lsp")]
fn hierarchy_list(app: &App) -> Option<(String, Vec<PathBuf>)> {
    let ps = app.workspace_search.as_ref()?;
    Some((
        ps.title.clone()?,
        ps.hits.iter().map(|h| h.path.clone()).collect(),
    ))
}

/// T620: the call- and type-hierarchy actions in a live `App` against a mock
/// server: the result list is titled by direction, `Alt+D` flips callers and
/// callees against the same prepared item, an empty reply says so instead of
/// opening a list (and a flip with no results keeps the list it had), and
/// closing the list forgets the hierarchy.
#[test]
#[cfg(feature = "lsp")]
fn hierarchy_actions_list_results_and_alt_d_flips_the_direction() {
    let has_python = std::process::Command::new("python3")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success());
    if !has_python {
        eprintln!("python3 not available; skipping");
        return;
    }
    let root = unique_dir("lsp-hierarchy");
    let mock = root.join("mock_hierarchy.py");
    fs::write(&mock, MOCK_HIERARCHY_SERVER).unwrap();
    let file = root.join("a.rs");
    fs::write(&file, "fn f() {}\n").unwrap();
    let mut settings = Settings::default();
    settings.lsp_servers.push(vix::settings::LspServer {
        language_id: "rust".into(),
        extensions: vec!["rs".into()],
        command: vec![
            "python3".into(),
            mock.to_string_lossy().into_owned(),
            "alpha".into(),
        ],
    });
    let mut app = app_at_with(&root, settings);
    app.open_initial(&file);
    app.poll_lsp(); // spawns the server and opens the document

    let timeout = Duration::from_secs(15);
    app.run_action("lsp.call_hierarchy");
    wait_until(
        &mut app,
        App::poll_lsp,
        |a| hierarchy_list(a).is_some(),
        timeout,
    );
    let (title, paths) = hierarchy_list(&app).unwrap();
    assert_eq!(title, "Callers");
    assert_eq!(paths, [PathBuf::from("/alpha/caller.rs")]);
    let panel_status = &app.workspace_search.as_ref().unwrap().status;
    assert!(panel_status.contains("Alt+D"), "status: {panel_status}");

    app.on_key(alt(KeyCode::Char('d')));
    wait_until(
        &mut app,
        App::poll_lsp,
        |a| hierarchy_list(a).is_some_and(|(t, _)| t == "Callees"),
        timeout,
    );
    assert_eq!(
        hierarchy_list(&app).unwrap().1,
        [PathBuf::from("/alpha/callee.rs")],
        "the callee itself, from the same server"
    );
    app.on_key(alt(KeyCode::Char('d')));
    wait_until(
        &mut app,
        App::poll_lsp,
        |a| hierarchy_list(a).is_some_and(|(t, _)| t == "Callers"),
        timeout,
    );
    app.on_key(esc());
    assert!(app.workspace_search.is_none());

    // Type hierarchy: no subtypes, so a status line instead of a list.
    app.run_action("lsp.type_hierarchy_subtypes");
    wait_until(
        &mut app,
        App::poll_lsp,
        |a| a.status.contains("Subtypes"),
        timeout,
    );
    assert!(
        app.workspace_search.is_none(),
        "an empty reply opens no list"
    );
    app.run_action("lsp.type_hierarchy_supertypes");
    wait_until(
        &mut app,
        App::poll_lsp,
        |a| hierarchy_list(a).is_some(),
        timeout,
    );
    let (title, paths) = hierarchy_list(&app).unwrap();
    assert_eq!(title, "Supertypes");
    assert_eq!(paths, [PathBuf::from("/alpha/base.rs")]);
    // Alt+D asks for subtypes; there are none, so the supertypes list stays.
    app.status.clear();
    app.on_key(alt(KeyCode::Char('d')));
    wait_until(
        &mut app,
        App::poll_lsp,
        |a| a.status.contains("Subtypes"),
        timeout,
    );
    assert_eq!(hierarchy_list(&app).unwrap().0, "Supertypes");

    app.lsp.shutdown();
    let _ = fs::remove_dir_all(&root);
}

/// A built-in language server waits for workspace trust: opening a file it
/// would serve asks first, naming it, and only yes makes it handle the file.
#[test]
fn a_builtin_language_server_starts_only_in_a_trusted_workspace() {
    let ago = || {
        std::time::Instant::now()
            .checked_sub(std::time::Duration::from_secs(1))
            .unwrap()
    };
    let dir = unique_dir("lsp-builtin-trust");
    let file = dir.join("main.rs");
    fs::write(&file, "fn main() {}\n").unwrap();
    let mut app = app_at(&dir);
    app.lsp_probe = Some(|p| p == "rust-analyzer");
    app.open_initial(&file);
    let prompt = app.script_trust.as_ref().expect("asks before starting it");
    assert_eq!(prompt.language_server.as_deref(), Some("rust-analyzer"));
    assert!(!app.lsp.handles(&file), "nothing starts before the answer");
    app.script_trust_opened_at = Some(ago());
    app.on_key(key('y'));
    assert!(app.script_trust.is_none());
    assert!(
        app.lsp.handles(&file),
        "trusted: the built-in server handles .rs"
    );

    // Declined: nothing starts, and reopening does not ask again.
    let dir = unique_dir("lsp-builtin-decline");
    let file = dir.join("main.rs");
    fs::write(&file, "fn main() {}\n").unwrap();
    let mut app = app_at(&dir);
    app.lsp_probe = Some(|p| p == "rust-analyzer");
    app.open_initial(&file);
    app.script_trust_opened_at = Some(ago());
    app.on_key(key('n'));
    assert!(!app.lsp.handles(&file));
    app.run_action("file.close");
    app.open_initial(&file);
    assert!(app.script_trust.is_none(), "a no is remembered");

    // No built-in for the file, or none installed: no question.
    let dir = unique_dir("lsp-builtin-none");
    fs::write(dir.join("notes.txt"), "x\n").unwrap();
    fs::write(dir.join("main.rs"), "fn main() {}\n").unwrap();
    let mut app = app_at(&dir);
    app.lsp_probe = Some(|_| false);
    app.open_initial(&dir.join("main.rs"));
    assert!(app.script_trust.is_none(), "rust-analyzer is not installed");
    app.lsp_probe = Some(|_| true);
    app.open_initial(&dir.join("notes.txt"));
    assert!(app.script_trust.is_none(), "no built-in serves .txt");
    for d in [
        "lsp-builtin-trust",
        "lsp-builtin-decline",
        "lsp-builtin-none",
    ] {
        fs::remove_dir_all(unique_dir(d)).ok();
    }
}

/// Opening a file in a workspace with no trust decision looks up only the
/// built-in servers for that file's extension, never all of them: each
/// lookup stats every `PATH` entry, and looking up all twelve programs on a
/// long `PATH` held up the first screen by ~90 ms (T830).
#[test]
fn opening_a_file_looks_up_only_its_own_language_server() {
    thread_local! {
        static ASKED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    fn probe(program: &str) -> bool {
        ASKED.with(|a| a.borrow_mut().push(program.to_string()));
        false
    }
    let asked = || ASKED.with(|a| a.borrow_mut().drain(..).collect::<Vec<_>>());
    let dir = unique_dir("lsp-builtin-lookups");
    fs::write(dir.join("server.log"), "started\n").unwrap();
    fs::write(dir.join("main.rs"), "fn main() {}\n").unwrap();
    let mut app = app_at(&dir);
    app.lsp_probe = Some(probe);
    app.open_initial(&dir.join("server.log"));
    assert_eq!(asked(), Vec::<String>::new(), "no built-in serves .log");
    app.open_initial(&dir.join("main.rs"));
    assert_eq!(asked(), ["rust-analyzer"]);
    fs::remove_dir_all(&dir).ok();
}

/// A trusted workspace looks up a built-in language server when the first
/// file of its language opens, never all twelve programs at startup: each
/// lookup stats every `PATH` entry, tens of milliseconds before the first
/// screen on a long `PATH` (T830).
#[test]
fn a_trusted_workspace_looks_up_each_language_server_when_its_first_file_opens() {
    thread_local! {
        static ASKED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    fn probe(program: &str) -> bool {
        ASKED.with(|a| a.borrow_mut().push(program.to_string()));
        program == "rust-analyzer"
    }
    let asked = || ASKED.with(|a| a.borrow_mut().drain(..).collect::<Vec<_>>());
    let dir = unique_dir("lsp-builtin-lazy");
    let session = dir.join("session.toml");
    for (name, text) in [
        ("main.rs", "fn main() {}\n"),
        ("lib.rs", "pub fn f() {}\n"),
        ("notes.txt", "x\n"),
        ("app.py", "print(1)\n"),
        ("main.go", "package main\n"),
    ] {
        fs::write(dir.join(name), text).unwrap();
    }

    // Trust the workspace the way a user does.
    let mut app = app_at(&dir).with_session_path(session.clone());
    app.lsp_probe = Some(|p| p == "rust-analyzer");
    app.open_initial(&dir.join("main.rs"));
    app.script_trust_opened_at =
        std::time::Instant::now().checked_sub(std::time::Duration::from_secs(1));
    app.on_key(key('y'));
    assert!(
        app.lsp.handles(&dir.join("main.rs")),
        "the open file's server"
    );

    // The next launch, with a file no built-in serves: no lookup at all.
    let mut app = app_at(&dir).with_session_path(session);
    app.lsp_probe = Some(probe);
    let notes = dir.join("notes.txt");
    let cli = <crate::cli::Cli as clap::Parser>::try_parse_from(["vix", &*notes.to_string_lossy()])
        .unwrap();
    app.start(&cli).unwrap();
    assert!(app.script_trust.is_none(), "already trusted");
    assert_eq!(
        asked(),
        Vec::<String>::new(),
        "nothing looked up at startup"
    );
    assert!(!app.lsp.is_active());

    // Each language's first file looks up its own server, once.
    app.open_initial(&dir.join("main.rs"));
    assert_eq!(asked(), ["rust-analyzer"]);
    assert!(app.lsp.handles(&dir.join("main.rs")));
    app.open_initial(&dir.join("lib.rs"));
    assert_eq!(asked(), Vec::<String>::new(), "rust was looked up already");
    app.open_initial(&dir.join("app.py"));
    assert_eq!(
        asked(),
        ["pyright-langserver", "basedpyright-langserver", "pylsp"]
    );
    assert!(!app.lsp.handles(&dir.join("app.py")), "none installed");
    app.open_initial(&dir.join("app.py"));
    assert_eq!(asked(), Vec::<String>::new(), "not found is remembered too");

    // A file made active some other way is looked up before the next poll.
    app.editor.open(&dir.join("main.go"), false).unwrap();
    app.poll_lsp();
    assert_eq!(asked(), ["gopls"]);
    app.poll_lsp();
    assert_eq!(asked(), Vec::<String>::new());

    app.lsp.shutdown();
    fs::remove_dir_all(&dir).ok();
}

// T907: install hints, alternatives and additions. The probe stands in for
// `PATH`: a fake server is "on PATH" when it is in `INSTALLED`, and nothing
// here polls, so no server process is ever started.
thread_local! {
    static INSTALLED: std::cell::RefCell<Vec<&'static str>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

fn fake_on_path(program: &str) -> bool {
    INSTALLED.with(|i| i.borrow().contains(&program))
}

fn install_fakes(programs: &[&'static str]) {
    INSTALLED.with(|i| *i.borrow_mut() = programs.to_vec());
}

/// A workspace trusted the way a user trusts one (its `.vix/settings.toml`
/// asks), with the fake `PATH` probe.
fn trusted_workspace(tag: &str, files: &[(&str, &str)]) -> (App, PathBuf) {
    let dir = unique_dir(tag);
    fs::remove_dir_all(&dir).ok();
    fs::create_dir_all(dir.join(".vix")).unwrap();
    fs::write(dir.join(".vix/settings.toml"), "tab_width = 4\n").unwrap();
    for (name, text) in files {
        fs::write(dir.join(name), text).unwrap();
    }
    let mut app = app_at(&dir).with_session_path(dir.join("session.toml"));
    app.settings.subsystems.lsp_enabled = true;
    app.lsp_probe = Some(fake_on_path);
    app.maybe_prompt_script_trust();
    app.script_trust_opened_at =
        std::time::Instant::now().checked_sub(std::time::Duration::from_secs(2));
    app.on_key(key('y'));
    assert!(app.script_trust.is_none(), "trusted");
    (app, dir)
}

/// Each configured server as (name, command line).
fn configured(app: &App) -> Vec<(String, String)> {
    app.lsp
        .statuses()
        .into_iter()
        .map(|s| (s.language_id, s.command))
        .collect()
}

fn message_texts(app: &App) -> Vec<String> {
    app.messages.items.iter().map(|m| m.text.clone()).collect()
}

/// A built-in language with none of its servers installed says how to
/// install one, once per lookup; after installing it, LSP → Restart Server
/// looks the language up again and adds it.
#[test]
fn a_missing_builtin_server_says_how_to_install_it() {
    install_fakes(&[]);
    let (mut app, dir) = trusted_workspace(
        "lsp-hint-missing",
        &[("main.rs", "fn main() {}\n"), ("lib.rs", "pub fn f() {}\n")],
    );
    let before = app.messages.items.len();
    app.open_initial(&dir.join("main.rs"));
    let new: Vec<String> = message_texts(&app).split_off(before);
    assert_eq!(new.len(), 1, "{new:?}");
    assert!(
        new[0].contains("`rustup component add rust-analyzer`"),
        "{}",
        new[0]
    );
    assert!(!app.lsp.handles(&dir.join("main.rs")));
    app.open_initial(&dir.join("lib.rs"));
    assert_eq!(
        app.messages.items.len(),
        before + 1,
        "rust was looked up already"
    );

    install_fakes(&["rust-analyzer"]);
    app.refresh_builtin_lsp_servers_for(&dir.join("main.rs"));
    assert_eq!(configured(&app), [("rust".into(), "rust-analyzer".into())]);
    assert_eq!(
        app.messages.items.len(),
        before + 1,
        "installed: no warning"
    );
    app.lsp.shutdown();
    fs::remove_dir_all(&dir).ok();
}

/// T1002: a language server the user's `lsp_servers` sets for a language is
/// named when its program is not installed, once, and not when it is.
#[test]
fn a_missing_configured_server_is_named() {
    let server = |program: &str| vix_settings::LspServer {
        language_id: "rust".into(),
        extensions: vec!["rs".into()],
        command: vec![program.into(), "--stdio".into()],
    };
    install_fakes(&[]);
    let (mut app, dir) = trusted_workspace(
        "lsp-configured-missing",
        &[("main.rs", "fn main() {}\n"), ("lib.rs", "pub fn f() {}\n")],
    );
    app.settings.lsp_servers = vec![server("my-rust-ls")];
    let before = app.messages.items.len();
    app.open_initial(&dir.join("main.rs"));
    let new: Vec<String> = message_texts(&app).split_off(before);
    let want = t!(
        "msg.lsp_configured_missing",
        language = "rust",
        program = "my-rust-ls"
    )
    .to_string();
    assert_eq!(new, [want], "one warning naming the program");
    app.open_initial(&dir.join("lib.rs"));
    assert_eq!(
        app.messages.items.len(),
        before + 1,
        "rust was looked up already"
    );
    app.lsp.shutdown();
    fs::remove_dir_all(&dir).ok();

    install_fakes(&["my-rust-ls"]);
    let (mut app, dir) =
        trusted_workspace("lsp-configured-present", &[("main.rs", "fn main() {}\n")]);
    app.settings.lsp_servers = vec![server("my-rust-ls")];
    let before = app.messages.items.len();
    app.open_initial(&dir.join("main.rs"));
    assert_eq!(app.messages.items.len(), before, "installed: no warning");
    app.lsp.shutdown();
    fs::remove_dir_all(&dir).ok();
}

/// A language's alternatives: the first installed one runs, unless
/// `lsp_preferred` picks another that is installed.
#[test]
fn a_setting_picks_among_a_languages_alternatives() {
    install_fakes(&["pyright-langserver", "basedpyright-langserver", "pylsp"]);
    let (mut app, dir) = trusted_workspace("lsp-hint-prefer", &[("app.py", "print(1)\n")]);
    app.open_initial(&dir.join("app.py"));
    assert_eq!(
        configured(&app),
        [("python".into(), "pyright-langserver --stdio".into())]
    );
    app.lsp.shutdown();

    let (mut app, dir) = trusted_workspace("lsp-hint-prefer2", &[("app.py", "print(1)\n")]);
    app.settings
        .lsp_preferred
        .insert("python".into(), "pylsp".into());
    app.open_initial(&dir.join("app.py"));
    assert_eq!(configured(&app), [("python".into(), "pylsp".into())]);
    app.lsp.shutdown();

    // Preferred but not installed: the first installed alternative, quietly.
    install_fakes(&["basedpyright-langserver"]);
    let (mut app, dir2) = trusted_workspace("lsp-hint-prefer3", &[("app.py", "print(1)\n")]);
    app.settings
        .lsp_preferred
        .insert("python".into(), "pylsp".into());
    let before = app.messages.items.len();
    app.open_initial(&dir2.join("app.py"));
    assert_eq!(
        configured(&app),
        [("python".into(), "basedpyright-langserver --stdio".into())]
    );
    assert_eq!(app.messages.items.len(), before);
    app.lsp.shutdown();
    for d in [dir, dir2, unique_dir("lsp-hint-prefer")] {
        fs::remove_dir_all(d).ok();
    }
}

/// Additions run beside the main server only in a project that configures
/// them: Ruff for a `ruff.toml` or a `[tool.ruff]` table, Biome for a
/// `biome.json`. One the project configures but that is not installed gets
/// an install hint; your own `lsp_servers` entry for the language drops the
/// built-in and its additions.
#[test]
fn additions_run_only_in_projects_that_use_them() {
    install_fakes(&[
        "basedpyright-langserver",
        "ruff",
        "typescript-language-server",
        "biome",
    ]);
    let files = [("app.py", "print(1)\n"), ("index.ts", "let x = 1;\n")];
    let open_both = |app: &mut App, dir: &Path| {
        app.open_initial(&dir.join("app.py"));
        app.open_initial(&dir.join("index.ts"));
    };

    let (mut app, plain) = trusted_workspace("lsp-add-none", &files);
    open_both(&mut app, &plain);
    assert_eq!(
        configured(&app),
        [
            ("python".into(), "basedpyright-langserver --stdio".into()),
            (
                "typescript".into(),
                "typescript-language-server --stdio".into()
            ),
        ]
    );
    app.lsp.shutdown();

    let (mut app, used) = trusted_workspace(
        "lsp-add-used",
        &[
            files[0],
            files[1],
            (
                "pyproject.toml",
                "[project]\nname = \"x\"\n\n[tool.ruff.lint]\nselect = [\"E\"]\n",
            ),
            ("biome.json", "{}\n"),
        ],
    );
    open_both(&mut app, &used);
    assert_eq!(
        configured(&app),
        [
            ("python".into(), "basedpyright-langserver --stdio".into()),
            ("python:ruff".into(), "ruff server".into()),
            (
                "typescript".into(),
                "typescript-language-server --stdio".into()
            ),
            ("typescript:biome".into(), "biome lsp-proxy".into()),
        ]
    );
    assert!(app.lsp.handles(&used.join("app.py")));
    app.lsp.shutdown();

    // Configured by the project but not installed: a hint, and the main
    // server still runs.
    install_fakes(&["basedpyright-langserver"]);
    let (mut app, missing) = trusted_workspace(
        "lsp-add-missing",
        &[files[0], ("ruff.toml", "line-length = 88\n")],
    );
    let before = app.messages.items.len();
    app.open_initial(&missing.join("app.py"));
    let new: Vec<String> = message_texts(&app).split_off(before);
    assert_eq!(new.len(), 1, "{new:?}");
    assert!(new[0].contains("`pip install ruff`"), "{}", new[0]);
    assert_eq!(
        configured(&app),
        [("python".into(), "basedpyright-langserver --stdio".into())]
    );
    app.lsp.shutdown();

    // Your own server for .py: no built-in, no addition, no hint.
    install_fakes(&["basedpyright-langserver", "ruff"]);
    let (mut app, mine) = trusted_workspace(
        "lsp-add-mine",
        &[files[0], ("ruff.toml", "line-length = 88\n")],
    );
    app.settings.lsp_servers.push(vix_settings::LspServer {
        language_id: "python".into(),
        extensions: vec!["py".into()],
        command: vec!["my-python-server".into()],
    });
    app.open_initial(&mine.join("app.py"));
    assert!(
        configured(&app)
            .iter()
            .all(|(name, _)| name != "python:ruff"),
        "{:?}",
        configured(&app)
    );
    app.lsp.shutdown();
    for d in [plain, used, missing, mine] {
        fs::remove_dir_all(d).ok();
    }
}

/// The completion, hover and code-action popups draw wide and narrow, with
/// what they hold on screen; keys move the selection and Esc closes them.
#[test]
fn lsp_popups_draw_their_contents() {
    use crate::app::{CodeActionMenu, CompletionPopup, HoverPopup};
    use vix_lsp_core::CompletionItem;

    let mut app = app_at(Path::new("."));
    buffer_with(&mut app, "fn main() {\n    pri\n}\n", 0);
    app.editor.active_tab_mut().unwrap().editor.set_cursor(19);

    let items = vec![
        CompletionItem::new("println!", "println!"),
        CompletionItem::new("print!", "print!"),
        CompletionItem::new("private_fn", "private_fn"),
    ];
    app.completion = Some(CompletionPopup::new(items, false, 16, "pri"));
    let screen = draw_frame(&mut app, 120, 40);
    assert!(
        screen.contains("println!") && screen.contains("private_fn"),
        "{screen}"
    );
    draw_frame(&mut app, 40, 12);
    app.on_key(keycode(KeyCode::Down));
    draw_frame(&mut app, 120, 40);
    app.on_key(esc());
    assert!(app.completion.is_none(), "Esc closes the completion popup");

    app.hover = Some(HoverPopup {
        text: "fn main()\n\nThe program's **entry point**.".into(),
    });
    let screen = draw_frame(&mut app, 120, 40);
    assert!(screen.contains("entry point"), "{screen}");
    draw_frame(&mut app, 30, 8);
    app.hover = None;

    for refactor in [false, true] {
        app.code_actions = Some(CodeActionMenu {
            actions: vec![
                ("Add missing import".into(), Vec::new()),
                ("Extract function".into(), Vec::new()),
            ],
            selected: 1,
            refactor,
        });
        let screen = draw_frame(&mut app, 120, 40);
        assert!(screen.contains("Extract function"), "{screen}");
        draw_frame(&mut app, 30, 8);
    }
    app.on_key(esc());
    assert!(
        app.code_actions.is_none(),
        "Esc closes the code-action menu"
    );
}

/// A mock language server answering the everyday IDE requests with small,
/// fixed replies (one file, `a.rs`, holding `fn main() {\n    let 界x = 1;\n}`).
#[cfg(feature = "lsp")]
const MOCK_IDE_SERVER: &str = r"
import json, sys

def read_msg():
    length = None
    while True:
        line = sys.stdin.buffer.readline()
        if not line:
            return None
        line = line.strip()
        if not line:
            break
        if line.lower().startswith(b'content-length:'):
            length = int(line.split(b':')[1])
    return json.loads(sys.stdin.buffer.read(length))

def send(obj):
    data = json.dumps(obj).encode()
    sys.stdout.buffer.write(b'Content-Length: %d\r\n\r\n' % len(data) + data)
    sys.stdout.buffer.flush()

def rng(l1, c1, l2, c2):
    return {'start': {'line': l1, 'character': c1}, 'end': {'line': l2, 'character': c2}}

uri = None
while True:
    msg = read_msg()
    if msg is None:
        break
    method = msg.get('method')
    mid = msg.get('id')
    p = msg.get('params') or {}
    def reply(result):
        send({'jsonrpc': '2.0', 'id': mid, 'result': result})
    if method == 'initialize':
        reply({'capabilities': {
            'positionEncoding': 'utf-16', 'textDocumentSync': 1,
            'hoverProvider': True, 'definitionProvider': True, 'referencesProvider': True,
            'implementationProvider': True, 'declarationProvider': True,
            'typeDefinitionProvider': True,
            'documentSymbolProvider': True, 'workspaceSymbolProvider': True,
            'completionProvider': {'triggerCharacters': ['.']},
            'codeActionProvider': True, 'renameProvider': {'prepareProvider': True},
            'signatureHelpProvider': {'triggerCharacters': ['(']},
            'documentFormattingProvider': True, 'documentRangeFormattingProvider': True,
            'documentOnTypeFormattingProvider': {'firstTriggerCharacter': '\n'},
            'documentHighlightProvider': True,
            'selectionRangeProvider': True, 'linkedEditingRangeProvider': True}})
    elif method == 'textDocument/didOpen':
        uri = p['textDocument']['uri']
        send({'jsonrpc': '2.0', 'method': 'textDocument/publishDiagnostics', 'params': {
            'uri': uri, 'diagnostics': [
                {'range': rng(1, 8, 1, 10), 'severity': 2, 'message': 'unused variable', 'source': 'mock',
                 'relatedInformation': [{'location': {'uri': uri, 'range': rng(0, 3, 0, 7)},
                                         'message': 'in this function'}]},
                {'range': rng(0, 0, 0, 2), 'severity': 1, 'message': 'an error', 'code': 'E1'},
                {'range': rng(0, 5, 0, 5), 'severity': 3, 'message': 'an info note'},
                {'range': rng(2, 0, 2, 1), 'severity': 4, 'message': 'a hint'}]}})
    elif method == 'textDocument/hover':
        reply({'contents': {'kind': 'markdown', 'value': '```rust\nlet x: i32\n```\nA **mock** hover.'}})
    elif method in ('textDocument/definition', 'textDocument/implementation',
                    'textDocument/declaration', 'textDocument/typeDefinition'):
        reply({'uri': uri, 'range': rng(0, 3, 0, 7)})
    elif method == 'textDocument/references':
        reply([{'uri': uri, 'range': rng(0, 3, 0, 7)}, {'uri': uri, 'range': rng(1, 8, 1, 10)}])
    elif method == 'textDocument/documentSymbol':
        reply([{'name': 'main', 'kind': 12, 'range': rng(0, 0, 2, 1), 'selectionRange': rng(0, 3, 0, 7),
                'children': [{'name': 'x', 'kind': 13, 'range': rng(1, 4, 1, 15),
                              'selectionRange': rng(1, 8, 1, 10)}]}])
    elif method == 'workspace/symbol':
        reply([{'name': 'main', 'kind': 12, 'location': {'uri': uri, 'range': rng(0, 3, 0, 7)}}])
    elif method == 'textDocument/completion':
        reply({'isIncomplete': False, 'items': [
            {'label': 'println!', 'kind': 3, 'detail': 'macro'}, {'label': 'print!', 'kind': 3}]})
    elif method == 'textDocument/codeAction':
        reply([{'title': 'Prefix with underscore', 'kind': 'quickfix',
                'edit': {'changes': {uri: [{'range': rng(1, 8, 1, 8), 'newText': '_'}]}}},
               {'title': 'Extract function', 'kind': 'refactor.extract'}])
    elif method == 'textDocument/prepareRename':
        reply({'range': rng(1, 8, 1, 10), 'placeholder': '界x'})
    elif method == 'textDocument/rename':
        reply({'changes': {uri: [{'range': rng(1, 8, 1, 10), 'newText': p.get('newName', 'y')}]}})
    elif method == 'textDocument/signatureHelp':
        reply({'signatures': [{'label': 'fn main()', 'parameters': []}], 'activeSignature': 0})
    elif method in ('textDocument/formatting', 'textDocument/rangeFormatting',
                    'textDocument/onTypeFormatting'):
        reply([{'range': rng(1, 0, 1, 4), 'newText': '    '}])
    elif method == 'textDocument/documentHighlight':
        reply([{'range': rng(1, 8, 1, 10), 'kind': 3}])
    elif method == 'textDocument/selectionRange':
        reply([{'range': rng(1, 8, 1, 10), 'parent': {'range': rng(1, 4, 1, 15)}}])
    elif method == 'textDocument/linkedEditingRange':
        reply({'ranges': [rng(1, 8, 1, 10)]})
    elif method == 'shutdown':
        reply(None)
    elif method == 'exit':
        break
    elif mid is not None:
        reply(None)
";

/// Every `lsp.*` action against a live mock server in a real `App`: each
/// reply is applied and drawn (lists, popups, edits), then dismissed.
#[test]
#[cfg(feature = "lsp")]
fn every_lsp_action_applies_a_mock_servers_reply() {
    let has_python = std::process::Command::new("python3")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success());
    if !has_python {
        eprintln!("python3 not available; skipping");
        return;
    }
    let root = unique_dir("lsp-ide");
    let mock = root.join("mock_ide.py");
    fs::write(&mock, MOCK_IDE_SERVER).unwrap();
    let file = root.join("a.rs");
    fs::write(&file, "fn main() {\n    let 界x = 1;\n}\n").unwrap();
    let mut settings = Settings::default();
    settings.lsp_servers.push(vix::settings::LspServer {
        language_id: "rust".into(),
        extensions: vec!["rs".into()],
        command: vec!["python3".into(), mock.to_string_lossy().into_owned()],
    });
    let mut app = app_at_with(&root, settings);
    app.open_initial(&file);
    let timeout = Duration::from_secs(15);
    wait_until(
        &mut app,
        App::poll_lsp,
        |a| !a.lsp.diagnostics_for(&file).is_empty(),
        timeout,
    );
    draw_frame(&mut app, 120, 40);

    // Back on `a.rs` (Show Server Log opens a tab of its own), the cursor on
    // `界x`.
    let at_x = |app: &mut App| {
        app.open_initial(&file);
        app.editor.active_tab_mut().unwrap().editor.set_cursor(20);
    };
    let settle = |app: &mut App| {
        let until = Instant::now() + Duration::from_millis(400);
        while Instant::now() < until {
            app.poll_lsp();
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    for (action, shows) in [
        ("lsp.hover", Some("mock")),
        ("lsp.document_symbols", Some("Document Symbols")),
        ("lsp.references", Some("References")),
        ("lsp.workspace_symbols", None),
        ("lsp.code_action", Some("Prefix with underscore")),
        ("lsp.complete", None),
        ("lsp.signature_help", None),
        ("lsp.highlight", None),
        ("lsp.expand_selection", None),
        ("lsp.shrink_selection", None),
        ("lsp.linked_edit", None),
        ("lsp.diagnostics", Some("unused variable")),
        ("lsp.status", Some("rust")),
        ("lsp.show_log", None),
        ("lsp.format", None),
        ("nav.goto_definition", None),
        ("nav.goto_implementation", None),
        ("nav.goto_declaration", None),
        ("nav.goto_type_definition", None),
        ("nav.peek_definition", None),
        ("edit.cleanup", None),
    ] {
        at_x(&mut app);
        app.run_action(action);
        settle(&mut app);
        if let Some(text) = shows {
            let screen = screen_showing(&mut app, text, timeout);
            assert!(screen.contains(text), "{action}: {screen}");
        }
        draw_frame(&mut app, 50, 16);
        app.on_key(keycode(KeyCode::Down));
        draw_frame(&mut app, 120, 40);
        app.on_key(esc());
        app.on_key(esc());
    }

    // A code action's edit applies.
    at_x(&mut app);
    app.run_action("lsp.code_action");
    let until = Instant::now() + timeout;
    while app.code_actions.is_none() && Instant::now() < until {
        app.poll_lsp();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        app.code_actions.is_some(),
        "no code actions; status {:?}; log {}",
        app.status,
        app.lsp.server_log(&file)
    );
    app.on_key(keycode(KeyCode::Enter));
    settle(&mut app);
    assert!(
        app.editor.active_tab().unwrap().text().contains("_界x"),
        "{}",
        app.editor.active_tab().unwrap().text()
    );

    // Rename through the prompt, selection-scoped formatting & code actions,
    // diagnostic wrap-around, format-on-type on Enter, and lsp.restart.
    exercise_lsp_post_actions(&mut app, &file);

    app.lsp.shutdown();
    fs::remove_dir_all(&root).ok();
}

/// The screen once it shows `text`, or after `timeout`: a reply can take
/// longer than a fixed settle on a loaded machine.
#[cfg(feature = "lsp")]
fn screen_showing(app: &mut App, text: &str, timeout: Duration) -> String {
    let until = Instant::now() + timeout;
    loop {
        let screen = draw_frame(app, 120, 40);
        if screen.contains(text) || Instant::now() >= until {
            return screen;
        }
        app.poll_lsp();
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(feature = "lsp")]
fn exercise_lsp_post_actions(app: &mut App, file: &std::path::Path) {
    let at_x = |app: &mut App| {
        app.open_initial(file);
        app.editor.active_tab_mut().unwrap().editor.set_cursor(20);
    };
    let settle = |app: &mut App| {
        let until = Instant::now() + Duration::from_millis(400);
        while Instant::now() < until {
            app.poll_lsp();
            std::thread::sleep(Duration::from_millis(10));
        }
    };

    at_x(app);
    app.run_action("lsp.rename");
    settle(app);
    draw_frame(app, 120, 40);
    app.on_key(esc());

    at_x(app);
    app.editor.active_tab_mut().unwrap().editor.select_all();
    app.run_action("lsp.format");
    app.run_action("lsp.code_action");
    settle(app);
    app.on_key(esc());

    at_x(app);
    for _ in 0..5 {
        app.run_action("nav.next_issue");
    }
    for _ in 0..5 {
        app.run_action("nav.prev_issue");
    }

    app.settings.completion.format_on_type = true;
    app.on_key(keycode(KeyCode::Enter));
    settle(app);

    app.run_action("lsp.restart");
    settle(app);
}

/// A mock language server for T795 that reports `positionEncoding`
/// `argv[1]` and places every result at the `x` of `界💡x` (line 1 of the
/// open `a.rs` buffer, which exists only unsaved, and of the unopened
/// `b.rs`), in that encoding's code units, plus an ASCII control at
/// `main` (line 0, character 3) of `a.rs`.
#[cfg(feature = "lsp")]
const MOCK_ENCODING_SERVER: &str = r"
import json, sys

enc = sys.argv[1]
col = {'utf-8': 7, 'utf-16': 3, 'utf-32': 2}[enc]

def read_msg():
    length = None
    while True:
        line = sys.stdin.buffer.readline()
        if not line:
            return None
        line = line.strip()
        if not line:
            break
        if line.lower().startswith(b'content-length:'):
            length = int(line.split(b':')[1])
    return json.loads(sys.stdin.buffer.read(length))

def send(obj):
    data = json.dumps(obj).encode()
    sys.stdout.buffer.write(b'Content-Length: %d\r\n\r\n' % len(data) + data)
    sys.stdout.buffer.flush()

def rng(l, c):
    return {'start': {'line': l, 'character': c}, 'end': {'line': l, 'character': c + 1}}

a = None
b = None
while True:
    msg = read_msg()
    if msg is None:
        break
    method = msg.get('method')
    mid = msg.get('id')
    p = msg.get('params') or {}
    def reply(result):
        send({'jsonrpc': '2.0', 'id': mid, 'result': result})
    if method == 'initialize':
        reply({'capabilities': {
            'positionEncoding': enc, 'textDocumentSync': 1,
            'referencesProvider': True, 'documentSymbolProvider': True,
            'workspaceSymbolProvider': True}})
    elif method == 'textDocument/didOpen' and a is None:
        a = p['textDocument']['uri']
        b = a[:-len('a.rs')] + 'b.rs'
        send({'jsonrpc': '2.0', 'method': 'textDocument/publishDiagnostics', 'params': {
            'uri': a, 'diagnostics': [
                {'range': rng(1, col), 'severity': 2, 'message': 'wide target',
                 'relatedInformation': [{'location': {'uri': b, 'range': rng(1, col)},
                                         'message': 'related in b'}]},
                {'range': rng(0, 3), 'severity': 1, 'message': 'ascii control'}]}})
    elif method == 'textDocument/references':
        reply([{'uri': a, 'range': rng(1, col)}, {'uri': b, 'range': rng(1, col)},
               {'uri': a, 'range': rng(0, 3)}])
    elif method == 'textDocument/documentSymbol':
        reply([{'name': 'main', 'kind': 12, 'range': rng(0, 3), 'selectionRange': rng(0, 3)},
               {'name': 'x', 'kind': 13, 'range': rng(1, col), 'selectionRange': rng(1, col)}])
    elif method == 'workspace/symbol':
        reply([{'name': 'x', 'kind': 13, 'location': {'uri': b, 'range': rng(1, col)}},
               {'name': 'main', 'kind': 12, 'location': {'uri': a, 'range': rng(0, 3)}}])
    elif method == 'shutdown':
        reply(None)
    elif method == 'exit':
        break
    elif mid is not None:
        reply(None)
";

/// The active tab's file name and 1-based `(line, column)` of its cursor.
#[cfg(feature = "lsp")]
fn cursor_at(app: &App) -> (String, usize, usize) {
    let t = app.editor.active_tab().unwrap();
    let name = t
        .path
        .as_deref()
        .and_then(Path::file_name)
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let code = t.editor.code_ref();
    let cur = t.editor.get_cursor();
    let line = code.char_to_line(cur);
    (name, line + 1, cur - code.line_to_char(line) + 1)
}

/// T795: a document-symbol, workspace-symbol, reference, diagnostic and
/// related-information row each land on the `x` of `界💡x` -- editor
/// column 3 -- whether the server counts UTF-8 (7), UTF-16 (3) or UTF-32 (2)
/// code units, in an unsaved buffer and in a file only the jump opens; an
/// ASCII row lands on its plain column in every encoding.
#[test]
#[cfg(feature = "lsp")]
fn lsp_result_rows_convert_the_servers_position_encoding() {
    let has_python = std::process::Command::new("python3")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success());
    if !has_python {
        eprintln!("python3 not available; skipping");
        return;
    }
    for enc in ["utf-8", "utf-16", "utf-32"] {
        let root = unique_dir(&format!("lsp-encoding-{enc}"));
        let mock = root.join("mock_encoding.py");
        fs::write(&mock, MOCK_ENCODING_SERVER).unwrap();
        let a = root.join("a.rs");
        let b = root.join("b.rs");
        // On disk `a.rs` has no line 1: the target exists only unsaved.
        fs::write(&a, "fn main() {}\n").unwrap();
        fs::write(&b, "// b\n界💡x\n").unwrap();
        let mut settings = Settings::default();
        settings.lsp_servers.push(vix::settings::LspServer {
            language_id: "rust".into(),
            extensions: vec!["rs".into()],
            command: vec![
                "python3".into(),
                mock.to_string_lossy().into_owned(),
                enc.into(),
            ],
        });
        let mut app = app_at_with(&root, settings);
        app.open_initial(&a);
        buffer_with(&mut app, "fn main() {}\n界💡x\n", 0);
        app.editor.active_tab_mut().unwrap().dirty = true;
        let until = Instant::now() + Duration::from_secs(15);
        while app.lsp.diagnostics_for(&a).is_empty() && Instant::now() < until {
            app.poll_lsp();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            !app.lsp.diagnostics_for(&a).is_empty(),
            "{enc}: no diagnostics; log {}",
            app.lsp.server_log(&a)
        );
        // (action, row's file, row's 1-based line, expected column).
        let cases = [
            // The related location first, while `b.rs` is still unopened.
            ("lsp.diagnostics", "b.rs", 2, 3),
            ("lsp.diagnostics", "a.rs", 2, 3),
            ("lsp.diagnostics", "a.rs", 1, 4),
            ("lsp.references", "a.rs", 2, 3),
            ("lsp.references", "b.rs", 2, 3),
            ("lsp.references", "a.rs", 1, 4),
            ("lsp.document_symbols", "a.rs", 2, 3),
            ("lsp.document_symbols", "a.rs", 1, 4),
            ("lsp.workspace_symbols", "b.rs", 2, 3),
            ("lsp.workspace_symbols", "a.rs", 1, 4),
        ];
        for (action, file, line, col) in cases {
            app.open_initial(&a);
            app.workspace_search = None;
            app.run_action(action);
            if app.prompt.is_some() {
                // Workspace symbols asks for a query first.
                type_str(&mut app, "x");
                app.on_key(keycode(KeyCode::Enter));
            }
            let until = Instant::now() + Duration::from_secs(15);
            let shown = |s: &App| {
                s.workspace_search
                    .as_ref()
                    .is_some_and(|p| !p.hits.is_empty())
            };
            while !shown(&app) && Instant::now() < until {
                app.poll_lsp();
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(
                shown(&app),
                "{enc} {action}: no results; status {:?}; log {}",
                app.status,
                app.lsp.server_log(&a)
            );
            let ps = app.workspace_search.as_mut().unwrap();
            let idx = ps
                .hits
                .iter()
                .position(|h| h.path.file_name() == Some(file.as_ref()) && h.line == line)
                .unwrap_or_else(|| panic!("{enc} {action}: no {file}:{line} row"));
            ps.selected = idx;
            app.on_key(keycode(KeyCode::Enter));
            assert_eq!(
                cursor_at(&app),
                (file.to_string(), line, col),
                "{enc} {action} {file}:{line}"
            );
        }
        // The `a.rs` rows resolved against the unsaved buffer: the file
        // on disk still has no line 1.
        assert_eq!(fs::read_to_string(&a).unwrap(), "fn main() {}\n", "{enc}");
        app.open_initial(&a);
        assert!(
            app.editor.active_tab().unwrap().text().contains("界💡x"),
            "{enc}: the unsaved a.rs buffer is kept"
        );
        app.lsp.shutdown();
        fs::remove_dir_all(&root).ok();
    }
}

/// Answers `initialize`, publishes one diagnostic carrying `code`, `source`,
/// `data` and `tags` for the opened file, and writes each
/// `textDocument/codeAction` request's context to the file `argv[1]`.
#[cfg(feature = "lsp")]
const MOCK_CONTEXT_SERVER: &str = r"
import json, os, sys

log = sys.argv[1]

def write(path, text):
    with open(path + '.tmp', 'w') as f:
        f.write(text)
    os.replace(path + '.tmp', path)

def read_msg():
    length = None
    while True:
        line = sys.stdin.buffer.readline()
        if not line:
            return None
        line = line.strip()
        if not line:
            break
        if line.lower().startswith(b'content-length:'):
            length = int(line.split(b':')[1])
    return json.loads(sys.stdin.buffer.read(length))

def send(obj):
    data = json.dumps(obj).encode()
    sys.stdout.buffer.write(b'Content-Length: %d\r\n\r\n' % len(data) + data)
    sys.stdout.buffer.flush()

while True:
    msg = read_msg()
    if msg is None:
        break
    method = msg.get('method')
    mid = msg.get('id')
    p = msg.get('params') or {}
    if method == 'initialize':
        write(log + '.init', json.dumps(p['capabilities']['textDocument']['codeAction']))
        send({'jsonrpc': '2.0', 'id': mid, 'result': {'capabilities': {
            'positionEncoding': 'utf-16', 'textDocumentSync': 1, 'codeActionProvider': True}}})
    elif method == 'textDocument/didOpen':
        send({'jsonrpc': '2.0', 'method': 'textDocument/publishDiagnostics', 'params': {
            'uri': p['textDocument']['uri'], 'diagnostics': [
                {'range': {'start': {'line': 1, 'character': 4}, 'end': {'line': 1, 'character': 9}},
                 'severity': 2, 'message': 'self-assignment', 'source': 'assign',
                 'code': 'default', 'data': {'fix': 7}, 'tags': [1]}]}})
    elif method == 'textDocument/codeAction':
        write(log, json.dumps(p['context']))
        send({'jsonrpc': '2.0', 'id': mid, 'result': []})
    elif method == 'shutdown':
        send({'jsonrpc': '2.0', 'id': mid, 'result': None})
    elif method == 'exit':
        break
    elif mid is not None:
        send({'jsonrpc': '2.0', 'id': mid, 'result': None})
";

/// T902: a code-action request asks for literals and sends the diagnostics
/// back as the server sent them, `code`, `source`, `data` and `tags`
/// included; gopls matched nothing against a rebuilt one, and
/// rust-analyzer answered nothing without literal support.
#[test]
#[cfg(feature = "lsp")]
fn a_code_action_request_carries_the_servers_own_diagnostics() {
    let has_python = std::process::Command::new("python3")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success());
    if !has_python {
        eprintln!("python3 not available; skipping");
        return;
    }
    let root = unique_dir("lsp-action-context");
    let mock = root.join("mock_context.py");
    fs::write(&mock, MOCK_CONTEXT_SERVER).unwrap();
    let log = root.join("context.json");
    let file = root.join("a.rs");
    fs::write(&file, "fn main() {\n    x = x;\n}\n").unwrap();
    let mut settings = Settings::default();
    settings.lsp_servers.push(vix::settings::LspServer {
        language_id: "rust".into(),
        extensions: vec!["rs".into()],
        command: vec![
            "python3".into(),
            mock.to_string_lossy().into_owned(),
            log.to_string_lossy().into_owned(),
        ],
    });
    let mut app = app_at_with(&root, settings);
    app.open_initial(&file);
    let timeout = Duration::from_secs(15);
    wait_until(
        &mut app,
        App::poll_lsp,
        |a| !a.lsp.diagnostics_for(&file).is_empty(),
        timeout,
    );
    app.editor.active_tab_mut().unwrap().editor.set_cursor(16);
    app.run_action("lsp.code_action");
    wait_until(&mut app, App::poll_lsp, |_| log.is_file(), timeout);
    let context: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&log).unwrap()).unwrap();
    let init: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(root.join("context.json.init")).unwrap()).unwrap();
    app.lsp.shutdown();
    fs::remove_dir_all(&root).ok();

    let sent = &context["diagnostics"][0];
    assert_eq!(sent["code"], "default", "{context}");
    assert_eq!(sent["source"], "assign");
    assert_eq!(sent["data"], serde_json::json!({"fix": 7}));
    assert_eq!(sent["tags"], serde_json::json!([1]));
    assert!(
        init["codeActionLiteralSupport"]["codeActionKind"]["valueSet"]
            .as_array()
            .is_some_and(|kinds| kinds.contains(&serde_json::json!("quickfix"))),
        "{init}"
    );
}

/// T924: a mock language server that answers `initialize` only once the
/// file `go` exists in its directory (argv[1]), so a test holds it
/// starting; the first `workspace/symbol` reply comes with a `$/progress`
/// task begun (it is still indexing), the second ends that task first.
#[cfg(feature = "lsp")]
const MOCK_SLOW_SERVER: &str = r"
import sys, json, os, time

GO = os.path.join(sys.argv[1], 'go')

def read_msg():
    headers = {}
    while True:
        line = sys.stdin.buffer.readline()
        if not line:
            return None
        line = line.decode('ascii').strip()
        if line == '':
            break
        k, _, v = line.partition(':')
        headers[k.strip().lower()] = v.strip()
    n = int(headers.get('content-length', '0'))
    return json.loads(sys.stdin.buffer.read(n))

def send(obj):
    data = json.dumps(obj).encode('utf-8')
    sys.stdout.buffer.write(b'Content-Length: %d\r\n\r\n' % len(data))
    sys.stdout.buffer.write(data)
    sys.stdout.buffer.flush()

def progress(value):
    send({'jsonrpc': '2.0', 'method': '$/progress',
          'params': {'token': 'idx', 'value': value}})

asked = 0
while True:
    msg = read_msg()
    if msg is None:
        break
    method = msg.get('method')
    mid = msg.get('id')
    if method == 'initialize':
        while not os.path.exists(GO):
            time.sleep(0.02)
        send({'jsonrpc': '2.0', 'id': mid, 'result': {'capabilities': {
            'positionEncoding': 'utf-16', 'workspaceSymbolProvider': True}}})
    elif method == 'workspace/symbol':
        asked += 1
        if asked == 1:
            progress({'kind': 'begin', 'title': 'Indexing'})
        else:
            progress({'kind': 'end'})
        uri = 'file://' + os.path.join(sys.argv[1], 'a.rs')
        rng = {'start': {'line': 0, 'character': 3}, 'end': {'line': 0, 'character': 4}}
        send({'jsonrpc': '2.0', 'id': mid, 'result': [
            {'name': 'f', 'kind': 12, 'location': {'uri': uri, 'range': rng}}]})
    elif method == 'shutdown':
        send({'jsonrpc': '2.0', 'id': mid, 'result': None})
    elif method == 'exit':
        break
";

/// T924: workspace symbol search over a language server says on screen while
/// that server is starting, then while it is still indexing (a `$/progress`
/// task in flight), and stops saying so once the server is ready.
#[test]
#[cfg(feature = "lsp")]
fn workspace_symbols_say_when_the_language_server_is_not_ready() {
    let has_python = std::process::Command::new("python3")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success());
    if !has_python {
        eprintln!("python3 not available; skipping");
        return;
    }
    let root = unique_dir("lsp-readiness");
    let go = root.join("go");
    let _ = fs::remove_file(&go);
    let mock = root.join("mock_slow.py");
    fs::write(&mock, MOCK_SLOW_SERVER).unwrap();
    let file = root.join("a.rs");
    fs::write(&file, "fn f() {}\n").unwrap();
    let mut settings = Settings::default();
    settings.lsp_servers.push(crate::settings::LspServer {
        language_id: "rust".into(),
        extensions: vec!["rs".into()],
        command: vec![
            "python3".into(),
            mock.to_string_lossy().into_owned(),
            root.to_string_lossy().into_owned(),
        ],
    });
    let mut app = app_at_with(&root, settings);
    app.open_initial(&file);
    app.poll_lsp(); // spawns the server; it waits for `go` to initialize
    // The panel's own notice, not the status line's last message.
    let screen = |app: &mut App| {
        app.status.clear();
        let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(120, 30)).unwrap();
        term.draw(|f| crate::ui::draw(app, f)).unwrap();
        term.backend()
            .buffer()
            .content()
            .iter()
            .map(ratatui::buffer::Cell::symbol)
            .collect::<String>()
    };
    let ask = |app: &mut App| {
        app.run_action("lsp.workspace_symbols");
        let status = app.status.clone();
        app.on_key(KeyEvent::new(KeyCode::Char('f'), KeyModifiers::NONE));
        app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        status
    };

    // Starting: the prompt says so before the query is typed.
    let status = ask(&mut app);
    assert!(status.contains("is starting"), "{status}");

    // Ready to answer, but still indexing: the result list says so.
    fs::write(&go, "").unwrap();
    let timeout = Duration::from_secs(15);
    wait_until(
        &mut app,
        App::poll_lsp,
        |a| a.workspace_search.is_some(),
        timeout,
    );
    let shown = screen(&mut app);
    assert!(shown.contains("is busy (Indexing)"), "{shown}");

    // The second answer comes after the task ended: no notice.
    app.on_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert!(app.workspace_search.is_none());
    let status = ask(&mut app);
    assert!(!status.contains("is starting"), "{status}");
    wait_until(
        &mut app,
        App::poll_lsp,
        |a| a.workspace_search.is_some() && a.lsp.readiness(&file) == crate::lsp::Readiness::Ready,
        timeout,
    );
    let shown = screen(&mut app);
    assert!(!shown.contains("is busy"), "{shown}");
    assert!(!shown.contains("is starting"), "{shown}");
    let _ = fs::remove_dir_all(&root);
}

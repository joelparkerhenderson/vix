//! Named debug targets and the VS Code import (T821,
//! `crates/vix-tasks/spec` "Debug targets") through the real `App`, against
//! a scripted Python mock adapter, never a real one: a target in one package
//! launched while another package's file is active stops at its breakpoint
//! (from the Run menu, the palette and VS Code's F5), a failed prerequisite
//! leaves the adapter unstarted, a Python project's target starts the same
//! way, and the import previews before it saves.

use super::common::*;

/// A mock adapter that logs every request (to `argv[1]`) and stops at the
/// first breakpoint it was sent, or at line 1 of the launched program.
const MOCK: &str = r"
import sys, json
log = open(sys.argv[1], 'a')
stop = None
program = None

def send(m):
    b = json.dumps(m).encode()
    sys.stdout.buffer.write(b'Content-Length: %d\r\n\r\n' % len(b) + b)
    sys.stdout.buffer.flush()

def read():
    n = None
    while True:
        line = sys.stdin.buffer.readline()
        if not line:
            return None
        line = line.strip()
        if not line:
            break
        if line.lower().startswith(b'content-length:'):
            n = int(line.split(b':')[1])
    return json.loads(sys.stdin.buffer.read(n))

def ok(req, body=None):
    send({'type':'response','request_seq':req['seq'],'success':True,
          'command':req['command'],'body':body or {}})

while True:
    req = read()
    if req is None:
        break
    cmd = req['command']
    args = req.get('arguments', {})
    log.write(json.dumps(req) + '\n')
    log.flush()
    if cmd == 'initialize':
        ok(req, {})
        send({'type':'event','event':'initialized'})
    elif cmd == 'launch':
        program = args.get('program')
        ok(req)
    elif cmd == 'setBreakpoints':
        bps = args.get('breakpoints', [])
        if bps and stop is None:
            stop = (args['source']['path'], bps[0]['line'])
        ok(req, {'breakpoints': [{'verified': True, 'line': b['line']} for b in bps]})
    elif cmd == 'configurationDone':
        ok(req)
        send({'type':'event','event':'stopped','body':{'reason':'breakpoint','threadId':1}})
    elif cmd == 'threads':
        ok(req, {'threads':[{'id':1,'name':'main'}]})
    elif cmd == 'stackTrace':
        path, line = stop if stop else (program, 1)
        ok(req, {'stackFrames':[{'id':1,'name':'main','line':line,'source':{'path':path}}]})
    elif cmd == 'scopes':
        ok(req, {'scopes':[]})
    elif cmd == 'continue':
        ok(req, {'allThreadsContinued': True})
    elif cmd == 'disconnect':
        ok(req)
        break
    else:
        ok(req)
";

fn python_available() -> bool {
    std::process::Command::new("python3")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

/// The arguments of every `command` request the mock logged.
fn requests(log: &Path, command: &str) -> Vec<serde_json::Value> {
    fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter(|v| v["command"] == command)
        .map(|v| v["arguments"].clone())
        .collect()
}

/// Drain the command runner and the debugger until `pred` holds.
fn wait(app: &mut App, pred: impl FnMut(&App) -> bool) {
    wait_until(
        app,
        |a| {
            a.poll_command();
            a.poll_dap();
        },
        pred,
        Duration::from_secs(20),
    );
}

fn active_path(app: &App) -> PathBuf {
    app.editor
        .active_tab()
        .and_then(|t| t.path.clone())
        .unwrap_or_default()
}

/// Stopped in `file` (a path ending), at 1-based `line`.
fn stopped_in(app: &App, file: &str, line: usize) -> bool {
    app.dap.is_stopped()
        && active_path(app).ends_with(file)
        && app
            .editor
            .active_tab()
            .is_some_and(|t| t.editor.cursor_line() + 1 == line)
}

/// A workspace with two packages, a `run.toml` from `run_toml`, the mock
/// adapter registered as `adapter_id` (for an extension no file here has,
/// so nothing is found by the active file), the VS Code keymap, a
/// breakpoint on line 2 of `pkg_a/main.mock` and `pkg_b/other.mock`
/// active. Returns `None` without `python3`.
fn workspace(tag: &str, adapter_id: &str, run_toml: &str) -> Option<(App, PathBuf, PathBuf)> {
    if !python_available() {
        eprintln!("python3 not available; skipping");
        return None;
    }
    let dir = unique_dir(tag);
    let _ = fs::remove_dir_all(dir.join(".vix"));
    for sub in [".vix", "pkg_a", "pkg_b"] {
        fs::create_dir_all(dir.join(sub)).unwrap();
    }
    fs::write(dir.join("pkg_a/main.mock"), "a = 1\nb = 2\nc = 3\n").unwrap();
    fs::write(dir.join("pkg_b/other.mock"), "z = 9\n").unwrap();
    fs::write(dir.join(".vix/run.toml"), run_toml).unwrap();
    let mock = dir.join("mock_dap.py");
    let log = dir.join("requests.log");
    let _ = fs::remove_file(&log);
    fs::write(&mock, MOCK).unwrap();
    let mut settings = Settings::default();
    "vscode-macos".clone_into(&mut settings.keymap);
    settings.debug_adapters = vec![vix::dap::DebugAdapter::new(
        adapter_id,
        vec!["nothing-has-this".into()],
        vec![
            "python3".into(),
            mock.display().to_string(),
            log.display().to_string(),
        ],
    )];
    let mut app = app_at_with(&dir, settings);
    app.open_initial(&dir.join("pkg_a/main.mock"));
    app.run_action("cursor_down");
    app.run_action("run.toggle_breakpoint");
    assert_eq!(app.active_breakpoints(), vec![2]);
    app.open_initial(&dir.join("pkg_b/other.mock"));
    Some((app, dir, log))
}

const TARGET: &str = "[[config]]\nname = 'build'\ncommand = 'echo built-a'\n\n\
     [[debug]]\nname = 'a'\nadapter = 'mock'\nbefore = ['build']\n\
     program = 'pkg_a/main.mock'\nargs = ['--flag', 'two words']\ncwd = 'pkg_a'\n\
     env = { MODE = 'test' }\n";

/// Check the launch the mock received and the stop in the other package.
fn assert_stopped_in_pkg_a(app: &mut App, log: &Path, launches: usize) {
    wait(app, |a| stopped_in(a, "pkg_a/main.mock", 2));
    assert!(
        app.bottom_dock
            .lines
            .iter()
            .any(|l| l.trim_end() == "built-a"),
        "the prerequisite ran first: {:?}",
        app.bottom_dock.lines
    );
    let launch = requests(log, "launch");
    assert_eq!(launch.len(), launches, "{launch:?}");
    let last = &launch[launches - 1];
    assert!(
        Path::new(last["program"].as_str().unwrap()).ends_with("pkg_a/main.mock"),
        "{last}"
    );
    assert_eq!(last["args"], serde_json::json!(["--flag", "two words"]));
    assert!(Path::new(last["cwd"].as_str().unwrap()).ends_with("pkg_a"));
    assert_eq!(last["env"], serde_json::json!({"MODE": "test"}));
}

#[test]
fn a_named_target_stops_in_another_package_from_menu_palette_and_f5() {
    let Some((mut app, dir, log)) = workspace("t821-target", "mock", TARGET) else {
        return;
    };
    // Run → Start goes by the active file, which no adapter handles.
    app.run_action("run.start");
    assert_eq!(app.status, t!("status.debug_no_adapter"));

    // 1. The Run menu.
    app.on_key(keycode(KeyCode::F(10)));
    let menus = vix::menu::menus();
    let run_idx = menus
        .iter()
        .position(|m| m.items.iter().any(|i| i.action == "run.debug_target"))
        .unwrap();
    for _ in 0..run_idx {
        app.on_key(keycode(KeyCode::Right));
    }
    let item = menus[run_idx]
        .items
        .iter()
        .position(|i| i.action == "run.debug_target")
        .unwrap();
    for _ in 0..=menus[run_idx].items.len() {
        if app.menu.item == Some(item) {
            break;
        }
        app.on_key(keycode(KeyCode::Down));
    }
    assert_eq!(app.menu.selected_action(), Some("run.debug_target"));
    app.on_key(keycode(KeyCode::Enter));
    let rows = app
        .choice_list
        .as_ref()
        .expect("the target picker")
        .panel
        .rows
        .clone();
    assert_eq!(rows, ["a  -  mock: pkg_a/main.mock"]);
    app.on_key(keycode(KeyCode::Enter));
    assert_stopped_in_pkg_a(&mut app, &log, 1);
    app.run_action("run.stop");
    assert!(!app.dap.is_active());

    // 2. The palette, from the other package's file again.
    app.open_initial(&dir.join("pkg_b/other.mock"));
    app.run_action("tools.palette");
    for c in ">Debug: Debug Target".chars() {
        app.on_key(key(c));
    }
    match &app.palette.as_ref().unwrap().entries[0].action {
        vix::palette::Action::RunCommand(a) => assert_eq!(a, "run.debug_target"),
        _ => panic!("expected a command entry"),
    }
    app.on_key(keycode(KeyCode::Enter));
    app.on_key(keycode(KeyCode::Enter));
    assert_stopped_in_pkg_a(&mut app, &log, 2);
    app.run_action("run.stop");

    // 3. F5 (VS Code keymap): starts the last target, then continues.
    app.open_initial(&dir.join("pkg_b/other.mock"));
    app.on_key(func(5));
    assert_stopped_in_pkg_a(&mut app, &log, 3);
    app.on_key(func(5));
    wait(&mut app, |_| !requests(&log, "continue").is_empty());
    // Shift+F5 stops.
    app.on_key(KeyEvent::new(KeyCode::F(5), KeyModifiers::SHIFT));
    assert!(!app.dap.is_active());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_failed_prerequisite_leaves_the_adapter_unstarted() {
    let run = "[[config]]\nname = 'build'\ncommand = 'exit 3'\n\n\
               [[debug]]\nname = 'a'\nadapter = 'mock'\nbefore = ['build']\n\
               program = 'pkg_a/main.mock'\n";
    let Some((mut app, dir, log)) = workspace("t821-fail", "mock", run) else {
        return;
    };
    app.on_key(func(5)); // the only target
    wait(&mut app, |a| {
        a.bottom_dock.lines.iter().any(|l| l.starts_with("[exit "))
    });
    // One more drain: nothing may start after the failure.
    app.poll_dap();
    assert!(!app.dap.is_active(), "the adapter was not started");
    assert_eq!(requests(&log, "initialize").len(), 0, "the mock never ran");
    assert_eq!(
        app.status,
        t!(
            "status.debug_target_prerequisite_failed",
            name = "a",
            code = 3
        )
    );
    assert!(active_path(&app).ends_with("pkg_b/other.mock"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn an_unknown_adapter_id_starts_nothing() {
    let run = "[[debug]]\nname = 'a'\nadapter = 'lldb'\nprogram = 'pkg_a/main.mock'\n";
    let Some((mut app, dir, log)) = workspace("t821-noadapter", "mock", run) else {
        return;
    };
    app.on_key(func(5));
    assert!(!app.dap.is_active());
    assert_eq!(
        app.status,
        t!("status.debug_target_no_adapter", adapter = "lldb")
    );
    assert_eq!(requests(&log, "initialize").len(), 0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_python_project_target_stops_at_its_breakpoint() {
    let run = "[[debug]]\nname = 'app'\nadapter = 'debugpy'\nprogram = 'app/main.py'\n";
    let Some((mut app, dir, log)) = workspace("t821-python", "debugpy", run) else {
        return;
    };
    fs::create_dir_all(dir.join("app")).unwrap();
    fs::write(
        dir.join("app/main.py"),
        "def main():\n    x = 1\n    print(x)\n\nmain()\n",
    )
    .unwrap();
    // Drop the .mock breakpoint and set one on line 3 of the Python file.
    app.open_initial(&dir.join("pkg_a/main.mock"));
    app.run_action("run.toggle_breakpoint");
    app.open_initial(&dir.join("app/main.py"));
    app.run_action("cursor_down");
    app.run_action("cursor_down");
    app.run_action("run.toggle_breakpoint");
    assert_eq!(app.active_breakpoints(), vec![3]);
    app.open_initial(&dir.join("pkg_b/other.mock"));

    app.run_action("run.debug_target");
    app.on_key(keycode(KeyCode::Enter));
    wait(&mut app, |a| stopped_in(a, "app/main.py", 3));
    let launch = requests(&log, "launch");
    assert!(Path::new(launch[0]["program"].as_str().unwrap()).ends_with("app/main.py"));
    let _ = fs::remove_dir_all(&dir);
}

const VSCODE_TASKS: &str = r#"{
  // comments are fine
  "version": "2.0.0",
  "tasks": [
    { "label": "build", "type": "shell", "command": "echo", "args": ["built"], "problemMatcher": [] },
    { "label": "watch", "type": "npm", "script": "watch" }
  ]
}"#;

const VSCODE_LAUNCH: &str = r#"{
  "version": "0.2.0",
  "configurations": [
    { "name": "a", "type": "mock", "request": "launch",
      "program": "${workspaceFolder}/pkg_a/main.mock", "preLaunchTask": "build" },
    { "name": "here", "type": "mock", "request": "launch", "program": "${file}" },
  ]
}"#;

/// A workspace with `.vscode` files and an isolated session that records
/// the trust decision `trusted` (`None`: never asked).
fn import_workspace(tag: &str, trusted: Option<bool>) -> (App, PathBuf) {
    let dir = unique_dir(tag);
    let _ = fs::remove_dir_all(dir.join(".vix"));
    fs::create_dir_all(dir.join(".vscode")).unwrap();
    fs::write(dir.join(".vscode/tasks.json"), VSCODE_TASKS).unwrap();
    fs::write(dir.join(".vscode/launch.json"), VSCODE_LAUNCH).unwrap();
    let session = isolated_session_path();
    if trusted.is_some() {
        let mut s = vix_session::Session::default();
        let key = dunce::canonicalize(&dir).unwrap_or_else(|_| dir.clone());
        s.set_scripts_trusted(&key.to_string_lossy(), trusted);
        s.save_to(&session).unwrap();
    }
    let mut settings = Settings::default();
    settings.debug_adapters = vec![vix::dap::DebugAdapter::new(
        "mock",
        vec!["mock".into()],
        vec!["true".into()],
    )];
    let mut app = App::new(dir.clone(), settings).with_session_path(session);
    app.layout.editor = Rect::new(0, 0, 80, 24);
    (app, dir)
}

#[test]
fn the_vscode_import_previews_then_saves_into_run_toml() {
    let (mut app, dir) = import_workspace("t821-import", None);
    app.run_action("project.import_vscode");
    let rows = app
        .choice_list
        .as_ref()
        .expect("the preview")
        .panel
        .rows
        .clone();
    assert!(
        rows.iter()
            .any(|r| r.contains("build") && r.contains("echo built")),
        "{rows:?}"
    );
    assert!(
        rows.iter().any(|r| r.contains("pkg_a/main.mock")),
        "{rows:?}"
    );
    assert!(
        rows.iter().any(|r| r.contains("${file}")),
        "unresolved: {rows:?}"
    );
    assert!(
        rows.iter().any(|r| r.contains("npm")),
        "extension type: {rows:?}"
    );
    assert!(
        rows.iter().any(|r| r.contains("problemMatcher")),
        "unsupported: {rows:?}"
    );
    assert!(
        !dir.join(".vix/run.toml").exists(),
        "nothing saved before Enter"
    );

    // Esc saves nothing.
    app.on_key(esc());
    assert!(!dir.join(".vix/run.toml").exists());

    app.run_action("project.import_vscode");
    app.on_key(keycode(KeyCode::Enter));
    assert_eq!(
        app.status,
        t!("status.vscode_import_saved", configs = 1, targets = 2)
    );
    let targets = vix::tasks::debug_target::load(&dir).unwrap();
    let names: Vec<&str> = targets.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["a", "here"]);
    assert_eq!(targets[0].program, "pkg_a/main.mock");
    assert_eq!(targets[0].before, ["build"]);
    let configs = vix::tasks::run_config::load(&dir).unwrap();
    assert_eq!(configs[0].command.as_deref(), Some("echo built"));

    // Importing again adds nothing: every name is already there.
    app.run_action("project.import_vscode");
    app.on_key(keycode(KeyCode::Enter));
    assert_eq!(app.status, t!("status.vscode_import_empty"));
    assert_eq!(vix::tasks::debug_target::load(&dir).unwrap().len(), 2);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_declined_workspace_previews_but_does_not_save() {
    let (mut app, dir) = import_workspace("t821-import-untrusted", Some(false));
    app.run_action("project.import_vscode");
    assert!(app.choice_list.is_some(), "the preview still opens");
    app.on_key(keycode(KeyCode::Enter));
    assert!(!dir.join(".vix/run.toml").exists());
    assert_eq!(app.status, t!("msg.vscode_import_untrusted"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn no_vscode_files_says_so() {
    let dir = unique_dir("t821-import-none");
    let _ = fs::remove_dir_all(dir.join(".vscode"));
    let mut app = app_at(&dir);
    app.run_action("project.import_vscode");
    assert!(app.choice_list.is_none());
    assert_eq!(app.status, t!("status.vscode_import_none"));
    let _ = fs::remove_dir_all(&dir);
}

/// A `.vix/run.toml` that does not parse is reported on the status line as
/// well as in Messages: Run → Debug Target… seemed to do nothing, the error
/// being in the (narrow, often scrolled) Messages dock only.
#[test]
fn an_invalid_run_toml_is_reported_on_the_status_line() {
    let dir = unique_dir("ux4-debug-invalid");
    fs::create_dir_all(dir.join(".vix")).unwrap();
    fs::write(
        dir.join(".vix/run.toml"),
        "[[debug]]\nname = \"demo\"\nadapter_id = \"lldb\"\n",
    )
    .unwrap();
    let mut app = app_at(&dir);
    app.run_action("run.debug_target");
    let prefix = t!("msg.run_config_parse", error = "").to_string();
    assert!(app.status.starts_with(prefix.trim_end()), "{}", app.status);
    assert!(!app.status.contains('\n'), "{}", app.status);
    assert!(
        app.messages
            .items
            .iter()
            .any(|m| m.text.starts_with(prefix.trim_end())),
        "also in Messages"
    );
}

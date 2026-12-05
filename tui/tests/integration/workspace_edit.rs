//! T819: a previewed multi-file edit applies what was reviewed and reports
//! the real outcome. One dirty open file (`a.rs`, holding unsaved work) and
//! one closed file (`b.rs`) against a mock UTF-16 language server whose code
//! action renames the `x` after `界` in both (a rename after a non-ASCII
//! character, in negotiated UTF-16 code units). Cancel, a file changed after
//! the preview, a write failure (and its revert), a clean apply, and a
//! server's `workspace/applyEdit` answered with what really happened.
#![allow(
    clippy::wildcard_imports,
    reason = "every test needs a handful of the shared helpers in common.rs"
)]

use crate::integration::common::*;

/// The mock server. `argv[1]` is a file each client reply to a
/// server-initiated request is appended to, one JSON object per line.
const MOCK_EDIT_SERVER: &str = r"
import json, sys

replies = sys.argv[1]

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

def rename(a, b, new):
    # The x after U+754C: UTF-16 character 9 on line 1 of both files.
    rng = {'start': {'line': 1, 'character': 9}, 'end': {'line': 1, 'character': 10}}
    return {'changes': {a: [{'range': rng, 'newText': new}],
                        b: [{'range': rng, 'newText': new}]}}

a = None
b = None
asks = 0
while True:
    msg = read_msg()
    if msg is None:
        break
    method = msg.get('method')
    mid = msg.get('id')
    p = msg.get('params') or {}
    def reply(result):
        send({'jsonrpc': '2.0', 'id': mid, 'result': result})
    if method is None and mid is not None:
        with open(replies, 'a') as f:
            f.write(json.dumps(msg) + '\n')
    elif method == 'initialize':
        reply({'capabilities': {'positionEncoding': 'utf-16', 'textDocumentSync': 1,
                                'codeActionProvider': True, 'hoverProvider': True}})
    elif method == 'textDocument/didOpen' and a is None:
        a = p['textDocument']['uri']
        b = a[:-len('a.rs')] + 'b.rs'
        send({'jsonrpc': '2.0', 'method': 'textDocument/publishDiagnostics', 'params': {
            'uri': a, 'diagnostics': [{'range': {'start': {'line': 0, 'character': 0},
                                                 'end': {'line': 0, 'character': 2}},
                                       'severity': 3, 'message': 'ready'}]}})
    elif method == 'textDocument/codeAction':
        reply([{'title': 'Rename x to y', 'kind': 'refactor.rewrite', 'edit': rename(a, b, 'y')}])
    elif method == 'textDocument/hover':
        asks += 1
        send({'jsonrpc': '2.0', 'id': 'srv-%d' % asks, 'method': 'workspace/applyEdit',
              'params': {'label': 'Rename x to z', 'edit': rename(a, b, 'z')}})
        reply(None)
    elif method == 'shutdown':
        reply(None)
    elif method == 'exit':
        break
    elif mid is not None:
        reply(None)
";

const A_DISK: &str = "fn main() {\n    let 界x = 1;\n}\n";
const A_UNSAVED: &str = "fn main() {\n    let 界x = 1;\n}\n// unsaved work\n";
const B_DISK: &str = "fn b() {\n    let 界x = 2;\n}\n";

/// Poll the language server for a while.
fn settle(app: &mut App) {
    let until = Instant::now() + Duration::from_millis(300);
    while Instant::now() < until {
        app.poll_lsp();
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The text of the tab open on `path`.
fn buffer(app: &App, path: &Path) -> String {
    app.editor
        .tabs
        .iter()
        .find(|t| t.path.as_deref() == Some(path))
        .map_or_else(String::new, vix::editor::Tab::text)
}

/// Whether the tab open on `path` has unsaved changes.
fn dirty(app: &App, path: &Path) -> bool {
    app.editor
        .tabs
        .iter()
        .any(|t| t.path.as_deref() == Some(path) && t.dirty)
}

/// Ask for the code action on `a` and preview it (`p` in the chooser).
fn preview(app: &mut App, a: &Path) {
    app.open_initial(a);
    app.run_action("lsp.code_action");
    let until = Instant::now() + Duration::from_secs(15);
    while app.code_actions.is_none() && Instant::now() < until {
        app.poll_lsp();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        app.code_actions.is_some(),
        "no code actions: {}",
        app.status
    );
    app.on_key(key('p'));
    assert!(app.pending_preview.is_some(), "{}", app.status);
    let screen = draw_frame(app, 120, 40);
    // A wide character takes two cells, the second drawn blank.
    assert!(
        screen.contains("+    let 界 y = 1;") && screen.contains("+    let 界 y = 2;"),
        "the diff of both files is shown: {screen}"
    );
    assert_eq!(
        app.status,
        t!("status.refactor_preview_pending").to_string()
    );
}

/// The replies the server has recorded so far.
fn server_replies(app: &mut App, file: &Path, want: usize) -> Vec<serde_json::Value> {
    let until = Instant::now() + Duration::from_secs(15);
    loop {
        app.poll_lsp();
        let lines: Vec<serde_json::Value> = fs::read_to_string(file)
            .unwrap_or_default()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        if lines.len() >= want || Instant::now() > until {
            return lines;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(unix)]
fn set_read_only(path: &Path, read_only: bool) {
    use std::os::unix::fs::PermissionsExt as _;
    let mode = if read_only { 0o444 } else { 0o644 };
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

/// Windows has only the read-only attribute.
#[cfg(not(unix))]
fn set_read_only(path: &Path, read_only: bool) {
    let mut permissions = fs::metadata(path).unwrap().permissions();
    permissions.set_readonly(read_only);
    fs::set_permissions(path, permissions).unwrap();
}

/// The app, the two files and the server's reply log.
struct Fx {
    app: App,
    root: PathBuf,
    a: PathBuf,
    b: PathBuf,
    replies: PathBuf,
}

impl Fx {
    /// Start the mock server on `a.rs` (holding unsaved work) and `b.rs`
    /// (closed); `None` without `python3`.
    fn start() -> Option<Self> {
        let has_python = std::process::Command::new("python3")
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success());
        if !has_python {
            eprintln!("python3 not available; skipping");
            return None;
        }
        // Canonical, as the tabs record their paths.
        let root = dunce::canonicalize(unique_dir("t819-workspace-edit")).unwrap();
        let mock = root.join("mock_edit.py");
        fs::write(&mock, MOCK_EDIT_SERVER).unwrap();
        let replies = root.join("replies.jsonl");
        let a = root.join("a.rs");
        let b = root.join("b.rs");
        fs::write(&a, A_DISK).unwrap();
        fs::write(&b, B_DISK).unwrap();
        let mut settings = Settings::default();
        settings.lsp_servers.push(vix::settings::LspServer {
            language_id: "rust".into(),
            extensions: vec!["rs".into()],
            command: vec![
                "python3".into(),
                mock.to_string_lossy().into_owned(),
                replies.to_string_lossy().into_owned(),
            ],
        });
        let mut app = app_at_with(&root, settings);
        app.open_initial(&a);
        buffer_with(&mut app, A_UNSAVED, 20);
        app.editor.active_tab_mut().unwrap().dirty = true;
        let until = Instant::now() + Duration::from_secs(15);
        while app.lsp.diagnostics_for(&a).is_empty() && Instant::now() < until {
            app.poll_lsp();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            !app.lsp.diagnostics_for(&a).is_empty(),
            "server not ready; log {}",
            app.lsp.server_log(&a)
        );
        settle(&mut app);
        Some(Self {
            app,
            root,
            a,
            b,
            replies,
        })
    }

    /// Nothing was changed: `a.rs` still holds its unsaved work (unsaved),
    /// on disk too, and `b.rs` holds `b_disk`.
    fn unchanged(&self, b_disk: &str) {
        assert_eq!(buffer(&self.app, &self.a), A_UNSAVED);
        assert!(dirty(&self.app, &self.a));
        assert_eq!(fs::read_to_string(&self.a).unwrap(), A_DISK);
        assert_eq!(fs::read_to_string(&self.b).unwrap(), b_disk);
    }

    /// Cancel, then a closed file changed after the preview.
    fn cancel_and_stale(&mut self) {
        // Esc in the preview tab changes nothing.
        preview(&mut self.app, &self.a);
        self.app.on_key(esc());
        assert!(self.app.pending_preview.is_none());
        assert_eq!(
            self.app.status,
            t!("status.refactor_preview_cancelled").to_string()
        );
        self.unchanged(B_DISK);

        // The closed file changes after the preview: nothing is applied and
        // the changed file is named.
        preview(&mut self.app, &self.a);
        let elsewhere = format!("{B_DISK}// edited elsewhere\n");
        fs::write(&self.b, &elsewhere).unwrap();
        self.app.on_key(keycode(KeyCode::Enter));
        assert!(self.app.pending_preview.is_none());
        assert!(
            self.app.status.contains("b.rs") && self.app.status.contains("Rename x to y"),
            "{}",
            self.app.status
        );
        self.unchanged(&elsewhere);
        fs::write(&self.b, B_DISK).unwrap();
    }

    /// A write failure: the open buffer changes, the read-only file is
    /// skipped and named, and the revert restores the pre-existing unsaved
    /// work (still unsaved).
    fn write_failure_and_revert(&mut self) {
        set_read_only(&self.b, true);
        preview(&mut self.app, &self.a);
        self.app.on_key(keycode(KeyCode::Enter));
        set_read_only(&self.b, false);
        assert_eq!(buffer(&self.app, &self.a), A_UNSAVED.replace("界x", "界y"));
        assert!(dirty(&self.app, &self.a));
        assert_eq!(fs::read_to_string(&self.a).unwrap(), A_DISK);
        assert_eq!(fs::read_to_string(&self.b).unwrap(), B_DISK);
        assert!(
            self.app.status.contains("a.rs") && self.app.status.contains("b.rs"),
            "changed and skipped files are named: {}",
            self.app.status
        );
        let screen = draw_frame(&mut self.app, 160, 40);
        assert!(screen.contains("b.rs"), "{screen}");
        self.app.run_action("lsp.revert_workspace_edit");
        assert_eq!(
            self.app.status,
            t!("status.workspace_edit_reverted", n = 1).to_string()
        );
        self.unchanged(B_DISK);
    }

    /// A clean apply: the dirty buffer in memory, the closed file on disk.
    fn clean_apply(&mut self) {
        preview(&mut self.app, &self.a);
        self.app.on_key(keycode(KeyCode::Enter));
        assert_eq!(buffer(&self.app, &self.a), A_UNSAVED.replace("界x", "界y"));
        assert_eq!(fs::read_to_string(&self.a).unwrap(), A_DISK);
        assert_eq!(
            fs::read_to_string(&self.b).unwrap(),
            B_DISK.replace("界x", "界y")
        );
        assert_eq!(self.app.status, t!("status.renamed_in", n = 2).to_string());
        self.app.run_action("lsp.revert_workspace_edit");
        self.unchanged(B_DISK);
        self.app.run_action("lsp.apply_previewed_edit");
        assert_eq!(
            self.app.status,
            t!("status.refactor_preview_none").to_string()
        );
    }

    /// A server's `workspace/applyEdit` is answered with the real outcome.
    fn server_apply_edit(&mut self) {
        self.app.open_initial(&self.a);
        self.app.run_action("lsp.hover");
        let got = server_replies(&mut self.app, &self.replies, 1);
        assert_eq!(
            got.len(),
            1,
            "no reply; log {}",
            self.app.lsp.server_log(&self.a)
        );
        assert_eq!(got[0]["id"], "srv-1");
        assert_eq!(got[0]["result"], serde_json::json!({"applied": true}));
        assert_eq!(buffer(&self.app, &self.a), A_UNSAVED.replace("界x", "界z"));
        assert_eq!(
            fs::read_to_string(&self.b).unwrap(),
            B_DISK.replace("界x", "界z")
        );
        self.app.run_action("lsp.revert_workspace_edit");
        self.unchanged(B_DISK);

        set_read_only(&self.b, true);
        self.app.open_initial(&self.a);
        self.app.run_action("lsp.hover");
        let got = server_replies(&mut self.app, &self.replies, 2);
        set_read_only(&self.b, false);
        assert_eq!(got.len(), 2, "no second reply");
        assert_eq!(got[1]["id"], "srv-2");
        assert_eq!(got[1]["result"]["applied"], false);
        let reason = got[1]["result"]["failureReason"]
            .as_str()
            .unwrap_or_default();
        assert!(
            reason.contains("b.rs") && reason.contains("; changed ") && reason.contains("a.rs"),
            "{reason}"
        );
        assert_eq!(fs::read_to_string(&self.b).unwrap(), B_DISK);
    }
}

#[test]
#[cfg(unix)]
fn a_previewed_multi_file_edit_applies_what_was_reviewed_and_reports_the_outcome() {
    let Some(mut fx) = Fx::start() else {
        return;
    };
    fx.cancel_and_stale();
    fx.write_failure_and_revert();
    fx.clean_apply();
    fx.server_apply_edit();
    fx.app.lsp.shutdown();
    fs::remove_dir_all(&fx.root).ok();
}

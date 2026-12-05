//! The language smoke (T902, T903): real language servers and debug
//! adapters driving the real `App` against the demo workspace's apps
//! (`tui/examples/demo-workspace/{rust,py,go,c,ts}-app`), each checked
//! against the results its own `smoke.toml` expects: what the user would
//! see (the completion list, the hover text, where the cursor lands, the rows
//! of a results panel, the text after an edit, the Test panel's rows, the
//! debugger's stop, frames, variables and output), never just that a reply
//! came.
//!
//! The tools are pinned in `tui/tests/fixtures/language-tools.toml`; a missing
//! tool, one at another version, or a toolchain the fixture needs that is not
//! installed, skips that part with a `SKIP` line saying why. Every test here
//! is ignored: they start real servers, compilers and debuggers and take
//! minutes, so they never run in `scripts/check` or CI.
//! `scripts/language-smoke [--lsp|--debug] [LANGUAGE…]` runs them (specs:
//! `crates/vix-lsp/spec` "Real-server smoke", `crates/vix-dap/spec` "Real-adapter
//! smoke").

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use serde::Deserialize;
use vix_input::KeyCode;

use super::common::*;
use crate::app::{App, PromptKind};
use crate::settings::{DebugAdapter, LspServer, Settings};

/// The demo workspace, whose apps are the fixtures.
const DEMO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/demo-workspace");
/// The pinned tools.
const TOOLS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/language-tools.toml"
);

/// How long a server may take to analyze a fixture before its first case.
const READY: Duration = Duration::from_secs(180);
/// How long one request may take to show its result.
const REPLY: Duration = Duration::from_secs(30);
/// How long a build, a test run or a debug session step may take.
const COMMAND: Duration = Duration::from_secs(600);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pins {
    tool: Vec<Tool>,
}

/// One pinned tool (see the comment at the top of the pins file).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Tool {
    name: String,
    language: String,
    kind: String,
    version: String,
    install: String,
    #[serde(default)]
    skip: Option<String>,
    candidates: Vec<Candidate>,
    #[serde(default)]
    version_args: Option<Vec<String>>,
    #[serde(default)]
    version_command: Option<Vec<String>>,
    /// Arguments a debug adapter's `launch` request always carries.
    #[serde(default)]
    launch: BTreeMap<String, String>,
}

/// One way to start a tool.
#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct Candidate {
    command: Vec<String>,
    #[serde(default)]
    env: BTreeMap<String, String>,
}

/// A tool that answered with its pinned version.
struct Found {
    /// The pin's name (a debug adapter's `adapter_id`).
    name: String,
    /// How to start it, any environment folded in as `env K=V …`.
    command: Vec<String>,
    /// The first line of its version output.
    version: String,
    /// The pin's `launch` table.
    launch: BTreeMap<String, String>,
}

/// What a fixture's `smoke.toml` expects.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Smoke {
    language: String,
    language_id: String,
    extensions: Vec<String>,
    #[serde(default)]
    lsp: Option<LspCases>,
    #[serde(default)]
    run: Option<RunCases>,
    #[serde(default)]
    debug: Option<DebugCases>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LspCases {
    open: Vec<String>,
    ready: String,
    #[serde(default)]
    completion: Option<Completion>,
    #[serde(default)]
    hover: Option<AtExpect>,
    #[serde(default)]
    definition: Option<AtExpect>,
    #[serde(default)]
    dependency_definition: Option<AtExpect>,
    #[serde(default)]
    references: Option<References>,
    #[serde(default)]
    quick_fix: Option<QuickFix>,
    #[serde(default)]
    rename: Option<Rename>,
    #[serde(default)]
    format: Option<Format>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Completion {
    at: String,
    expect: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AtExpect {
    at: String,
    expect: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct References {
    at: String,
    expect: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct QuickFix {
    at: String,
    diagnostic: String,
    fix: String,
    expect: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rename {
    at: String,
    to: String,
    expect: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Format {
    line: String,
    garbled: String,
    expect: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RunCases {
    requires: Vec<String>,
    task: String,
    output: String,
    test_command: String,
    tests: Vec<String>,
    failing: String,
    failing_at: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DebugCases {
    target: String,
    breakpoint: String,
    frame: String,
    variable: String,
    evaluate: Evaluate,
    step_over: usize,
    output: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Evaluate {
    expression: String,
    expect: String,
}

/// Each case's outcome, in order, printed as one `PASS`/`FAIL` line apiece.
struct Report {
    language: String,
    results: Vec<(String, Result<(), String>)>,
}

impl Report {
    fn new(language: &str) -> Self {
        Report {
            language: language.to_string(),
            results: Vec::new(),
        }
    }

    fn record(&mut self, case: &str, outcome: Result<(), String>) {
        match &outcome {
            Ok(()) => eprintln!("PASS {} {case}", self.language),
            Err(why) => eprintln!("FAIL {} {case}: {why}", self.language),
        }
        self.results.push((case.to_string(), outcome));
    }

    /// Fail the test when any case failed, naming them all.
    fn finish(self) {
        let failed: Vec<String> = self
            .results
            .iter()
            .filter_map(|(case, r)| r.as_ref().err().map(|why| format!("{case}: {why}")))
            .collect();
        assert!(
            failed.is_empty(),
            "{} smoke failed:\n{}",
            self.language,
            failed.join("\n")
        );
    }
}

/// Print why a part of a language's smoke did not run.
fn skip(language: &str, part: &str, why: &str) {
    eprintln!("SKIP {language} {part}: {why}");
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map_or_default(PathBuf::from)
}

/// Every path `word` names: `~/` is the home directory, and one `*` is
/// matched against the names in its directory, greatest first. A word
/// without `*` names itself.
fn expand(word: &str) -> Vec<String> {
    let word = match word.strip_prefix("~/") {
        Some(rest) => home().join(rest).to_string_lossy().into_owned(),
        None => word.to_string(),
    };
    let Some((before, after)) = word.split_once('*') else {
        return vec![word];
    };
    let (dir, prefix) = before.rsplit_once('/').unwrap_or((".", before));
    let (suffix, rest) = after
        .split_once('/')
        .map_or((after, String::new()), |(s, r)| (s, format!("/{r}")));
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| {
            n.len() >= prefix.len() + suffix.len() && n.starts_with(prefix) && n.ends_with(suffix)
        })
        .collect();
    names.sort();
    names.reverse();
    names
        .into_iter()
        .map(|n| format!("{dir}/{n}{rest}"))
        .collect()
}

/// The output of `argv` with `env` set, when it ran and exited 0.
fn output_of(command: &[String], env: &[(String, String)]) -> Option<String> {
    let (program, rest) = command.split_first()?;
    let out = Command::new(program)
        .args(rest)
        .envs(env.iter().cloned())
        .output()
        .ok()?;
    out.status.success().then(|| {
        format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    })
}

/// The pinned `kind` tool for `language`, started the first way that prints its
/// pinned version, or why there is none.
fn find_tool(language: &str, kind: &str) -> Result<Found, String> {
    let text = std::fs::read_to_string(TOOLS).map_err(|e| format!("{TOOLS}: {e}"))?;
    let pins: Pins = toml::from_str(&text).map_err(|e| format!("{TOOLS}: {e}"))?;
    let tool = pins
        .tool
        .into_iter()
        .find(|t| t.language == language && t.kind == kind)
        .ok_or_else(|| format!("no {kind} is pinned for {language}"))?;
    if let Some(why) = &tool.skip {
        return Err(format!("{}: {why}", tool.name));
    }
    if tool.version.is_empty() {
        return Err(format!(
            "{} is not pinned yet (install: {}; pin the version a passing run used)",
            tool.name, tool.install
        ));
    }
    let any_version = std::env::var_os("VIX_SMOKE_ANY_VERSION").is_some();
    let mut other: Option<String> = None;
    let mut tried = Vec::new();
    for candidate in &tool.candidates {
        let Some((first, extra)) = candidate.command.split_first() else {
            continue;
        };
        let env: Vec<(String, String)> = candidate
            .env
            .iter()
            .map(|(k, v)| {
                let value = expand(v).into_iter().next().unwrap_or_default();
                (k.clone(), value)
            })
            .collect();
        for program in expand(first) {
            let mut argv = vec![program];
            argv.extend(extra.iter().cloned());
            tried.push(argv.join(" "));
            let version_argv = tool.version_command.clone().unwrap_or_else(|| {
                let mut v = argv.clone();
                v.extend(
                    tool.version_args
                        .clone()
                        .unwrap_or_else(|| vec!["--version".to_string()]),
                );
                v
            });
            let Some(out) = output_of(&version_argv, &env) else {
                continue;
            };
            let line = out
                .lines()
                .map(str::trim)
                .find(|l| l.contains(&tool.version))
                .or_else(|| out.lines().map(str::trim).find(|l| !l.is_empty()))
                .unwrap_or("");
            if !out.contains(&tool.version) && !any_version {
                other.get_or_insert_with(|| line.to_string());
                continue;
            }
            let mut command: Vec<String> = Vec::new();
            if !env.is_empty() {
                command.push("env".to_string());
                command.extend(env.iter().map(|(k, v)| format!("{k}={v}")));
            }
            command.extend(argv);
            return Ok(Found {
                name: tool.name,
                command,
                version: line.to_string(),
                launch: tool.launch,
            });
        }
    }
    Err(match other {
        Some(found) => format!(
            "{} answered \"{found}\", but {} is pinned (VIX_SMOKE_ANY_VERSION=1 runs it anyway)",
            tool.name, tool.version
        ),
        None => format!(
            "{} {} not found (tried {}); install: {}",
            tool.name,
            tool.version,
            tried.join(", "),
            tool.install
        ),
    })
}

/// The fixture's expectations.
fn smoke(app_dir: &str) -> Smoke {
    let path = Path::new(DEMO).join(app_dir).join("smoke.toml");
    let text = std::fs::read_to_string(&path).unwrap();
    toml::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// A fresh copy of the fixture to edit, build and debug, its path resolved
/// (servers answer with real paths, and a temporary directory is often
/// behind a symbolic link).
fn copy_fixture(app_dir: &str, part: &str) -> PathBuf {
    let dir = unique_dir(&format!("lang-smoke-{app_dir}-{part}"));
    std::fs::remove_dir_all(&dir).unwrap();
    copy_tree(&Path::new(DEMO).join(app_dir), &dir);
    dunce::canonicalize(&dir).unwrap()
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let name = entry.file_name();
        let skip = [
            "target",
            "build",
            "node_modules",
            "__pycache__",
            ".pytest_cache",
        ];
        if skip.iter().any(|s| name == *s) {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            copy_tree(&path, &to.join(&name));
        } else {
            std::fs::copy(&path, to.join(&name)).unwrap();
        }
    }
}

/// `file:line[:column]`, 1-based, the column in characters.
fn place(spec: &str) -> (String, usize, usize) {
    let mut parts = spec.rsplitn(3, ':');
    let last = parts.next().unwrap_or_default();
    let middle = parts.next().unwrap_or_default();
    if let (Ok(line), Ok(col), Some(file)) =
        (middle.parse::<usize>(), last.parse::<usize>(), parts.next())
    {
        return (file.to_string(), line, col);
    }
    let (file, line) = spec.rsplit_once(':').unwrap();
    (file.to_string(), line.parse().unwrap(), 1)
}

/// Wait for `pred`, draining the language servers, the command runner and
/// the debugger the way the event loop does. `false` on a timeout.
fn settle(app: &mut App, timeout: Duration, mut pred: impl FnMut(&mut App) -> bool) -> bool {
    let end = Instant::now() + timeout;
    loop {
        app.poll_lsp();
        app.poll_command();
        app.poll_dap();
        if pred(app) {
            return true;
        }
        if Instant::now() >= end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Open `file` of the fixture at `root` with the cursor at `line`, `col`.
fn open_at(app: &mut App, root: &Path, spec: &str) -> PathBuf {
    let (file, line, col) = place(spec);
    let path = root.join(file);
    app.open_initial(&path);
    let tab = app.editor.active_tab_mut().unwrap();
    let index = {
        let code = tab.editor.code_ref();
        code.line_to_char(line - 1) + col - 1
    };
    tab.editor.set_cursor(index);
    app.poll_lsp();
    path
}

/// The active tab's path and 1-based cursor line and column.
fn cursor(app: &App) -> (PathBuf, usize, usize) {
    let Some(tab) = app.editor.active_tab() else {
        return (PathBuf::new(), 0, 0);
    };
    let code = tab.editor.code_ref();
    let at = tab.editor.get_cursor();
    let line = code.char_to_line(at);
    (
        tab.path.clone().unwrap_or_default(),
        line + 1,
        at - code.line_to_char(line) + 1,
    )
}

/// Line `line` (1-based) of `file`: its open buffer's text, else the disk's.
fn line_text(app: &App, root: &Path, file: &str, line: usize) -> Option<String> {
    let path = root.join(file);
    let text = app
        .editor
        .tabs
        .iter()
        .find(|t| t.path.as_deref() == Some(path.as_path()))
        .map_or_else(|| std::fs::read_to_string(&path).ok(), |t| Some(t.text()))?;
    text.lines().nth(line - 1).map(str::to_string)
}

/// Whether every `file:line:text` holds, else the first that does not.
fn lines_hold(app: &App, root: &Path, expect: &[String]) -> Result<(), String> {
    for spec in expect {
        let mut parts = spec.splitn(3, ':');
        let (Some(file), Some(line), Some(want)) = (parts.next(), parts.next(), parts.next())
        else {
            return Err(format!("bad expectation {spec:?}"));
        };
        let line: usize = line.parse().map_err(|_| format!("bad line in {spec:?}"))?;
        let got = line_text(app, root, file, line);
        if got.as_deref() != Some(want) {
            return Err(format!("{file}:{line} is {got:?}, expected {want:?}"));
        }
    }
    Ok(())
}

/// The three position requests the UTF-16 check repeats.
#[derive(Clone, Copy)]
enum Ask {
    Completion,
    Hover,
    Definition,
}

/// Ask at the cursor. `broken` skips the client's position mapping: the
/// request carries the editor's character column as if it were the
/// server's UTF-16 column, which is wrong after an emoji.
fn ask(app: &mut App, path: &Path, what: Ask, broken: bool) {
    if broken {
        let (_, line, col) = cursor(app);
        let (line, col) = (
            u32::try_from(line - 1).unwrap(),
            u32::try_from(col - 1).unwrap(),
        );
        match what {
            Ask::Completion => app.lsp.request_completion(path, line, col),
            Ask::Hover => app.lsp.request_hover(path, line, col),
            Ask::Definition => app.lsp.request_definition(path, line, col),
        }
    } else {
        app.run_action(match what {
            Ask::Completion => "lsp.complete",
            Ask::Hover => "lsp.hover",
            Ask::Definition => "nav.goto_definition",
        });
    }
}

fn completion(app: &mut App, root: &Path, case: &Completion, broken: bool) -> Result<(), String> {
    let path = open_at(app, root, &case.at);
    app.completion = None;
    ask(app, &path, Ask::Completion, broken);
    if !settle(app, REPLY, |a| a.completion.is_some()) {
        return Err(format!("no completion list; status {:?}", app.status));
    }
    let labels: Vec<String> = app
        .completion
        .take()
        .map_or_default(|p| p.items.iter().map(|i| i.label.trim().to_string()).collect());
    let missing: Vec<&String> = case.expect.iter().filter(|e| !labels.contains(e)).collect();
    if missing.is_empty() {
        Ok(())
    } else {
        let shown: Vec<&String> = labels.iter().take(12).collect();
        Err(format!(
            "{missing:?} not offered; the list starts {shown:?}"
        ))
    }
}

fn hover(app: &mut App, root: &Path, case: &AtExpect, broken: bool) -> Result<(), String> {
    let path = open_at(app, root, &case.at);
    app.hover = None;
    ask(app, &path, Ask::Hover, broken);
    if !settle(app, REPLY, |a| a.hover.is_some()) {
        return Err(format!("no hover; status {:?}", app.status));
    }
    let text = app.hover.take().map_or_default(|h| h.text);
    if text.contains(&case.expect) {
        Ok(())
    } else {
        Err(format!("hover {text:?} lacks {:?}", case.expect))
    }
}

/// Go to the definition at `case.at` and land on `case.expect`: a
/// `file:line:column` in the fixture, or (`exact` false) the end of a path outside
/// it, such as a standard library file.
fn definition(
    app: &mut App,
    root: &Path,
    case: &AtExpect,
    exact: bool,
    broken: bool,
) -> Result<(), String> {
    let path = open_at(app, root, &case.at);
    let before = cursor(app);
    ask(app, &path, Ask::Definition, broken);
    if !settle(app, REPLY, |a| cursor(a) != before) {
        return Err(format!("the cursor did not move; status {:?}", app.status));
    }
    let (at, line, col) = cursor(app);
    let landed = format!("{}:{line}:{col}", at.display());
    if exact {
        let (file, want_line, want_col) = place(&case.expect);
        if at == root.join(&file) && line == want_line && col == want_col {
            return Ok(());
        }
    } else if at
        .to_string_lossy()
        .replace('\\', "/")
        .ends_with(&case.expect)
    {
        return Ok(());
    }
    Err(format!("landed at {landed}, expected {}", case.expect))
}

fn references(app: &mut App, root: &Path, case: &References) -> Result<(), String> {
    open_at(app, root, &case.at);
    app.workspace_search = None;
    app.run_action("lsp.references");
    if !settle(app, REPLY, |a| {
        a.workspace_search
            .as_ref()
            .is_some_and(|ps| !ps.hits.is_empty())
    }) {
        return Err(format!("no references panel; status {:?}", app.status));
    }
    let mut rows: Vec<String> = app
        .workspace_search
        .take()
        .map_or_default(|ps| ps.hits.into_iter().map(|h| h.display).collect());
    rows.sort();
    let mut want = case.expect.clone();
    want.sort();
    if rows == want {
        Ok(())
    } else {
        Err(format!("rows {rows:?}, expected {want:?}"))
    }
}

fn quick_fix(app: &mut App, root: &Path, case: &QuickFix) -> Result<(), String> {
    let path = open_at(app, root, &case.at);
    let (_, line, _) = place(&case.at);
    let needle = case.diagnostic.to_lowercase();
    let shown = app.lsp.diagnostics_for(&path).iter().any(|d| {
        usize::try_from(d.range.start.line).ok() == Some(line - 1)
            && d.message.to_lowercase().contains(&needle)
    });
    if !shown {
        let all: Vec<String> = app
            .lsp
            .diagnostics_for(&path)
            .iter()
            .map(|d| format!("{}: {}", d.range.start.line + 1, d.message))
            .collect();
        return Err(format!(
            "no diagnostic {:?} on line {line}: {all:?}",
            case.diagnostic
        ));
    }
    app.code_actions = None;
    app.run_action("lsp.code_action");
    if !settle(app, REPLY, |a| a.code_actions.is_some()) {
        return Err(format!(
            "no code actions; status {:?}; server log ends {}",
            app.status,
            log_tail(app, &path)
        ));
    }
    let titles: Vec<String> = app
        .code_actions
        .as_ref()
        .map_or_default(|m| m.actions.iter().map(|a| a.0.clone()).collect());
    let Some(index) = titles.iter().position(|t| t.contains(&case.fix)) else {
        app.on_key(esc());
        return Err(format!("no {:?} among {titles:?}", case.fix));
    };
    for _ in 0..index {
        app.on_key(keycode(KeyCode::Down));
    }
    app.on_key(keycode(KeyCode::Enter));
    let mut last = Ok(());
    if settle(app, REPLY, |a| {
        last = lines_hold(a, root, &case.expect);
        last.is_ok()
    }) {
        Ok(())
    } else {
        Err(format!(
            "{}; status {:?}; server log ends {}",
            last.unwrap_err(),
            app.status,
            log_tail(app, &path)
        ))
    }
}

/// The end of the language server's log for `path`, for a failure message.
fn log_tail(app: &App, path: &Path) -> String {
    let log = app.lsp.server_log(path);
    let start = log.len().saturating_sub(3000);
    let start = (start..log.len())
        .find(|&i| log.is_char_boundary(i))
        .unwrap_or(log.len());
    log[start..].replace('\n', " | ")
}

fn rename(app: &mut App, root: &Path, case: &Rename) -> Result<(), String> {
    open_at(app, root, &case.at);
    app.run_action("lsp.rename");
    let asked = settle(app, REPLY, |a| {
        a.prompt
            .as_ref()
            .is_some_and(|p| p.kind == PromptKind::LspRename)
    });
    if !asked {
        return Err(format!("no rename prompt; status {:?}", app.status));
    }
    if let Some(p) = app.prompt.as_mut() {
        p.input.clone_from(&case.to);
    }
    app.on_key(keycode(KeyCode::Enter));
    let mut last = Ok(());
    if settle(app, REPLY, |a| {
        last = lines_hold(a, root, &case.expect);
        last.is_ok()
    }) {
        Ok(())
    } else {
        Err(format!("{}; status {:?}", last.unwrap_err(), app.status))
    }
}

fn format(app: &mut App, root: &Path, case: &Format) -> Result<(), String> {
    let (file, line, _) = place(&case.line);
    open_at(app, root, &format!("{file}:{line}:1"));
    let tab = app.editor.active_tab_mut().unwrap();
    let text: Vec<String> = tab
        .text()
        .lines()
        .enumerate()
        .map(|(i, l)| {
            if i + 1 == line {
                case.garbled.clone()
            } else {
                l.to_string()
            }
        })
        .collect();
    let mut text = text.join("\n");
    text.push('\n');
    tab.editor.set_content(&text);
    app.poll_lsp();
    app.run_action("lsp.format");
    let want = [format!("{file}:{line}:{}", case.expect)];
    let mut last = Ok(());
    if settle(app, REPLY, |a| {
        last = lines_hold(a, root, &want);
        last.is_ok()
    }) {
        Ok(())
    } else {
        last
    }
}

/// The real-server language smoke for the fixture in `app_dir` (T902).
fn lsp_smoke(app_dir: &str) {
    let smoke = smoke(app_dir);
    let lang = smoke.language.clone();
    let Some(cases) = smoke.lsp else {
        skip(&lang, "lsp", "the fixture lists no language-server cases");
        return;
    };
    let server = match find_tool(&lang, "server") {
        Ok(found) => found,
        Err(why) => return skip(&lang, "lsp", &why),
    };
    eprintln!(
        "RUN {lang} lsp: {} ({})",
        server.command.join(" "),
        server.version
    );
    let root = copy_fixture(app_dir, "lsp");
    let mut settings = Settings::default();
    settings.lsp_servers.push(LspServer {
        language_id: smoke.language_id.clone(),
        extensions: smoke.extensions.clone(),
        command: server.command,
    });
    let mut app = app_at_with(&root, settings);
    for file in &cases.open {
        app.open_initial(&root.join(file));
        app.poll_lsp();
    }
    let mut report = Report::new(&lang);
    let (ready_file, ready_line, _) = place(&cases.ready);
    let ready_path = root.join(&ready_file);
    let ready = settle(&mut app, READY, |a| {
        a.lsp
            .diagnostics_for(&ready_path)
            .iter()
            .any(|d| usize::try_from(d.range.start.line).ok() == Some(ready_line - 1))
    });
    report.record(
        "analyzes the project",
        if ready {
            Ok(())
        } else {
            Err(format!("no diagnostic on {} within {READY:?}", cases.ready))
        },
    );
    if ready {
        lsp_cases(&mut app, &root, &cases, &mut report);
    }
    app.lsp.shutdown();
    std::fs::remove_dir_all(&root).ok();
    report.finish();
}

fn lsp_cases(app: &mut App, root: &Path, cases: &LspCases, report: &mut Report) {
    if let Some(c) = &cases.completion {
        report.record("completion at a member", completion(app, root, c, false));
    }
    if let Some(c) = &cases.hover {
        report.record("hover", hover(app, root, c, false));
    }
    if let Some(c) = &cases.definition {
        report.record(
            "definition in the project",
            definition(app, root, c, true, false),
        );
    }
    if let Some(c) = &cases.dependency_definition {
        report.record(
            "definition in a dependency",
            definition(app, root, c, false, false),
        );
    }
    if let Some(c) = &cases.references {
        report.record("references", references(app, root, c));
    }
    // The same position cases with the column mapping broken: at least one
    // must fail, or the fixture no longer checks the UTF-16 column.
    let mut broken = Vec::new();
    if let Some(c) = &cases.completion {
        broken.push(completion(app, root, c, true).is_ok());
    }
    if let Some(c) = &cases.hover {
        broken.push(hover(app, root, c, true).is_ok());
    }
    if let Some(c) = &cases.definition {
        broken.push(definition(app, root, c, true, true).is_ok());
    }
    report.record(
        "a broken UTF-16 column fails a case",
        if broken.contains(&false) {
            Ok(())
        } else {
            Err(format!(
                "every one of {} position cases passed with the editor's column sent as the UTF-16 column",
                broken.len()
            ))
        },
    );
    if let Some(c) = &cases.quick_fix {
        report.record("a diagnostic's quick fix", quick_fix(app, root, c));
    }
    if let Some(c) = &cases.rename {
        report.record("rename across files", rename(app, root, c));
    }
    if let Some(c) = &cases.format {
        report.record("format", format(app, root, c));
    }
}

/// Whether `program` runs: its `--version` (or, for Go, `version`) exits 0.
fn runs(program: &str) -> bool {
    ["--version", "version"]
        .iter()
        .any(|arg| output_of(&[program.to_string(), (*arg).to_string()], &[]).is_some())
}

/// The bottom dock's lines since `from`.
fn dock_since(app: &App, from: usize) -> Vec<String> {
    app.bottom_dock
        .visible(usize::MAX)
        .iter()
        .skip(from)
        .cloned()
        .collect()
}

fn dock_len(app: &App) -> usize {
    app.bottom_dock.visible(usize::MAX).len()
}

/// Wait for the running command to end; its `[exit N]` line's code.
fn finish_command(app: &mut App, from: usize) -> Option<i32> {
    let mut code = None;
    settle(app, COMMAND, |a| {
        code = dock_since(a, from)
            .iter()
            .rev()
            .find_map(|l| l.strip_prefix("[exit ")?.strip_suffix(']')?.parse().ok());
        code.is_some() && !a.command_running()
    });
    code
}

/// Tools → Tasks…, the task named `name`: it exits 0 and prints `output`.
fn run_task(app: &mut App, root: &Path, name: &str, output: &str) -> Result<(), String> {
    let tasks = crate::tasks::task::from_vix_tasks(&crate::tasks::load(root));
    let Some(index) = tasks.iter().position(|t| t.name == name) else {
        return Err(format!("no task {name:?} in tasks.toml"));
    };
    let from = dock_len(app);
    app.run_action("tools.tasks");
    for _ in 0..index {
        app.on_key(keycode(KeyCode::Down));
    }
    app.on_key(keycode(KeyCode::Enter));
    let code = finish_command(app, from);
    let lines = dock_since(app, from);
    if code != Some(0) {
        return Err(format!("exit {code:?}: {}", tail(&lines)));
    }
    if lines.iter().any(|l| l.contains(output)) {
        Ok(())
    } else {
        Err(format!("no {output:?} in the output: {}", tail(&lines)))
    }
}

fn tail(lines: &[String]) -> String {
    let start = lines.len().saturating_sub(15);
    lines[start..].join(" | ")
}

/// Tools → Run Tests with `command`; the Test panel's rows as `(label, failed)`.
fn run_tests(app: &mut App, command: &str) -> Result<Vec<(String, bool)>, String> {
    app.settings.test_command = command.to_string();
    app.test_suite = None;
    let from = dock_len(app);
    app.run_action("tools.test");
    let code = finish_command(app, from);
    settle(app, REPLY, |a| a.test_suite.is_some());
    let rows: Vec<(String, bool)> = app
        .test_cases()
        .iter()
        .map(|c| {
            (
                c.label.clone(),
                c.status == crate::test_runner::Status::Fail,
            )
        })
        .collect();
    if rows.is_empty() {
        return Err(format!(
            "no rows (exit {code:?}, status {:?}): {}",
            app.status,
            tail(&dock_since(app, from))
        ));
    }
    Ok(rows)
}

/// The rows' labels, and whether exactly `failing` (if any) failed.
fn rows_are(
    rows: &[(String, bool)],
    tests: &[String],
    failing: Option<&str>,
) -> Result<(), String> {
    let mut labels: Vec<&str> = rows.iter().map(|(l, _)| l.as_str()).collect();
    labels.sort_unstable();
    let mut want: Vec<&str> = tests.iter().map(String::as_str).collect();
    want.sort_unstable();
    if labels != want {
        return Err(format!("rows {labels:?}, expected {want:?}"));
    }
    let failed: Vec<&str> = rows
        .iter()
        .filter(|(_, f)| *f)
        .map(|(l, _)| l.as_str())
        .collect();
    let want_failed: Vec<&str> = failing.into_iter().collect();
    if failed == want_failed {
        Ok(())
    } else {
        Err(format!("failed rows {failed:?}, expected {want_failed:?}"))
    }
}

/// Run, test, rerun the failed test and debug the fixture in `app_dir` (T903).
fn run_debug_smoke(app_dir: &str) {
    let smoke = smoke(app_dir);
    let lang = smoke.language.clone();
    let Some(run) = &smoke.run else {
        skip(&lang, "run", "the fixture lists no run cases");
        return;
    };
    if let Some(missing) = run.requires.iter().find(|p| !runs(p)) {
        skip(&lang, "run", &format!("{missing} is not installed"));
        return;
    }
    let root = copy_fixture(app_dir, "run");
    let adapter = find_tool(&lang, "adapter");
    let mut settings = Settings::default();
    if let Ok(found) = &adapter {
        eprintln!(
            "RUN {lang} debug: {} ({})",
            found.command.join(" "),
            found.version
        );
        let mut entry = DebugAdapter::new(
            found.name.clone(),
            smoke.extensions.clone(),
            found.command.clone(),
        );
        entry.launch.clone_from(&found.launch);
        settings.debug_adapters.push(entry);
    }
    let mut app = app_at_with(&root, settings);
    let mut report = Report::new(&lang);
    report.record("runs", run_task(&mut app, &root, &run.task, &run.output));
    test_cases(&mut app, &root, run, &mut report);
    match (&smoke.debug, adapter) {
        (_, Err(why)) => skip(&lang, "debug", &why),
        (Some(cases), Ok(_)) => debug_cases(&mut app, &root, cases, &mut report),
        (None, Ok(_)) => skip(&lang, "debug", "the fixture lists no debug cases"),
    }
    app.dap.stop();
    std::fs::remove_dir_all(&root).ok();
    report.finish();
}

fn test_cases(app: &mut App, root: &Path, run: &RunCases, report: &mut Report) {
    let passing =
        run_tests(app, &run.test_command).and_then(|rows| rows_are(&rows, &run.tests, None));
    report.record("runs its tests", passing);
    let failing_command = format!("env VIX_FIXTURE_FAIL=1 {}", run.test_command);
    let failing = run_tests(app, &failing_command)
        .and_then(|rows| rows_are(&rows, &run.tests, Some(&run.failing)));
    let failed = failing.is_ok();
    report.record("shows the opt-in failure", failing);
    if !failed {
        return;
    }
    app.run_action("tools.test_next_failure");
    let (file, line, _) = place(&run.failing_at);
    let (at, at_line, _) = cursor(app);
    report.record(
        "next failed test opens its source",
        if at == root.join(&file) && at_line == line {
            Ok(())
        } else {
            Err(format!(
                "at {}:{at_line}, expected {}",
                at.display(),
                run.failing_at
            ))
        },
    );
    // The rerun runs without VIX_FIXTURE_FAIL, so the case now passes, in
    // the same row.
    let before = app.test_cases().len();
    let from = dock_len(app);
    app.run_action("tools.test_rerun");
    let code = finish_command(app, from);
    let rerun = app
        .test_cases()
        .iter()
        .find(|c| c.label == run.failing)
        .map(|c| c.status);
    report.record(
        "reruns the failed test",
        if rerun == Some(crate::test_runner::Status::Pass) && app.test_cases().len() == before {
            Ok(())
        } else {
            Err(format!(
                "after the rerun (exit {code:?}) the row is {rerun:?} and there are {} rows (was {before}): {}",
                app.test_cases().len(),
                tail(&dock_since(app, from))
            ))
        },
    );
}

fn debug_cases(app: &mut App, root: &Path, cases: &DebugCases, report: &mut Report) {
    let (bp_file, bp_line, _) = place(&cases.breakpoint);
    open_at(app, root, &format!("{bp_file}:{bp_line}:1"));
    app.run_action("run.toggle_breakpoint");
    // Run → Debug Target…, the fixture's target.
    let targets = crate::tasks::debug_target::load(root).unwrap_or_default();
    let Some(index) = targets.iter().position(|t| t.name == cases.target) else {
        report.record(
            "stops at the breakpoint",
            Err(format!(
                "no debug target {:?} in .vix/run.toml",
                cases.target
            )),
        );
        return;
    };
    let started = dock_len(app);
    app.run_action("run.debug_target");
    for _ in 0..index {
        app.on_key(keycode(KeyCode::Down));
    }
    app.on_key(keycode(KeyCode::Enter));
    let stopped = settle(app, COMMAND, |a| a.dap.is_stopped());
    let (at, line, _) = cursor(app);
    let stop = if stopped && at == root.join(&bp_file) && line == bp_line {
        Ok(())
    } else {
        Err(format!(
            "stopped {stopped} at {}:{line}; status {:?}: {}",
            at.display(),
            app.status,
            tail(&dock_since(app, started))
        ))
    };
    let ok = stop.is_ok();
    report.record("stops at the breakpoint", stop);
    if ok {
        inspect(app, cases, report);
        step_and_resume(app, cases, started, report);
    }
}

/// Stopped: the frame in the call stack, the variable in Variables, and an
/// expression evaluated in the REPL.
fn inspect(app: &mut App, cases: &DebugCases, report: &mut Report) {
    settle(app, REPLY, |a| {
        a.dap_view.rows().iter().any(|r| {
            matches!(r.kind, crate::dap::view::RowKind::Node(_)) && r.label == cases.variable
        })
    });
    let rows = app.dap_view.rows();
    let frames: Vec<String> = rows
        .iter()
        .filter(|r| matches!(r.kind, crate::dap::view::RowKind::Frame(_)))
        .map(|r| r.label.clone())
        .collect();
    report.record(
        "reads the frames",
        if frames.iter().any(|f| f.contains(&cases.frame)) {
            Ok(())
        } else {
            Err(format!("frames {frames:?} lack {:?}", cases.frame))
        },
    );
    let variables: Vec<String> = rows
        .iter()
        .filter(|r| matches!(r.kind, crate::dap::view::RowKind::Node(_)))
        .map(|r| format!("{} = {}", r.label, r.detail))
        .collect();
    report.record(
        "reads a variable",
        if variables
            .iter()
            .any(|v| v.starts_with(&format!("{} = ", cases.variable)))
        {
            Ok(())
        } else {
            Err(format!("variables {variables:?} lack {:?}", cases.variable))
        },
    );
    let from = dock_len(app);
    app.run_action("run.repl");
    if let Some(p) = app.prompt.as_mut() {
        p.input.clone_from(&cases.evaluate.expression);
    }
    app.on_key(keycode(KeyCode::Enter));
    let mut seen = Vec::new();
    let evaluated = settle(app, REPLY, |a| {
        seen = dock_since(a, from);
        seen.iter().any(|l| l.contains(&cases.evaluate.expect))
    });
    report.record(
        "evaluates an expression",
        if evaluated {
            Ok(())
        } else {
            Err(format!(
                "no {:?} after evaluating: {}",
                cases.evaluate.expect,
                tail(&seen)
            ))
        },
    );
}

/// Step over to the next line, then continue to the program's end; its
/// output since `started` must show.
fn step_and_resume(app: &mut App, cases: &DebugCases, started: usize, report: &mut Report) {
    app.run_action("run.step_over");
    let on_next_line = settle(app, COMMAND, |a| {
        a.dap.is_stopped() && cursor(a).1 == cases.step_over
    });
    let (at, line, _) = cursor(app);
    report.record(
        "steps over",
        if on_next_line {
            Ok(())
        } else {
            Err(format!(
                "at {}:{line}, expected line {}",
                at.display(),
                cases.step_over
            ))
        },
    );
    app.run_action("run.continue");
    let ended = settle(app, COMMAND, |a| !a.dap.is_active());
    let out = dock_since(app, started);
    report.record(
        "resumes to the program's end",
        if ended && out.iter().any(|l| l.contains(&cases.output)) {
            Ok(())
        } else {
            Err(format!("ended {ended}, output: {}", tail(&out)))
        },
    );
}

macro_rules! smoke_tests {
    ($($lang:ident => $dir:literal),* $(,)?) => {
        mod lsp {
            $(
                #[test]
                #[ignore = "starts a real language server; run with scripts/language-smoke"]
                fn $lang() {
                    super::lsp_smoke($dir);
                }
            )*
        }
        mod run_debug {
            $(
                #[test]
                #[ignore = "builds, tests and debugs a real program; run with scripts/language-smoke"]
                fn $lang() {
                    super::run_debug_smoke($dir);
                }
            )*
        }
    };
}

smoke_tests! {
    rust => "rust-app",
    python => "py-app",
    go => "go-app",
    c => "c-app",
    typescript => "ts-app",
}

/// The pieces the smoke is built from, checked in the default run (no
/// tools needed): the pins and every fixture's expectations parse, a
/// position reads back, and a glob picks the greatest match.
#[test]
fn the_pins_and_every_fixture_s_expectations_parse() {
    let text = std::fs::read_to_string(TOOLS).unwrap();
    let pins: Pins = toml::from_str(&text).unwrap();
    for lang in ["rust", "python", "go", "c", "typescript"] {
        for kind in ["server", "adapter"] {
            assert!(
                pins.tool
                    .iter()
                    .any(|t| t.language == lang && t.kind == kind),
                "no {kind} pinned for {lang}"
            );
        }
    }
    for dir in ["rust-app", "py-app", "go-app", "c-app", "ts-app"] {
        let s = smoke(dir);
        assert!(s.run.is_some(), "{dir}: no run cases");
        for spec in s.lsp.iter().flat_map(|l| &l.open) {
            assert!(
                Path::new(DEMO).join(dir).join(spec).is_file(),
                "{dir}/{spec}"
            );
        }
    }
    assert_eq!(
        place("tests/stats.rs:8:35"),
        ("tests/stats.rs".to_string(), 8, 35)
    );
    assert_eq!(place("src/lib.rs:18"), ("src/lib.rs".to_string(), 18, 1));
    let dir = unique_dir("lang-smoke-glob");
    for name in ["tool-1.2", "tool-1.10", "other"] {
        std::fs::create_dir_all(dir.join(name).join("bin")).unwrap();
    }
    let found = expand(&format!("{}/tool-*/bin", dir.display()));
    let mut names: Vec<String> = found
        .iter()
        .map(|p| {
            p.trim_end_matches("/bin")
                .rsplit('/')
                .next()
                .unwrap()
                .to_string()
        })
        .collect();
    names.truncate(2);
    assert_eq!(names, ["tool-1.2", "tool-1.10"], "greatest name first");
    assert_eq!(expand("plain"), ["plain"]);
    std::fs::remove_dir_all(&dir).ok();
}

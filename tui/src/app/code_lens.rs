//! Code lenses (T726, `spec/ide-parity`): a language server's lenses
//! ("Run | Debug", "3 references") and local "Run test" lenses drawn as
//! dimmed virtual rows above their lines (`vix-editor-core`'s `lens.rs`
//! does the drawing), kept fresh, and run from the cursor's line.
//!
//! Refresh: a buffer's lenses are recomputed when it is first seen, after
//! edits (debounced by [`LENS_DEBOUNCE`] from the last change), on save and
//! when the server sends `workspace/codeLens/refresh`. Lenses the server sent
//! without a command are resolved (`codeLens/resolve`) only once their line
//! scrolls into view. Local "Run test" lenses come from `vix-tasks`'
//! test-at-point heuristics and are shown only where the server put no lens
//! on the same line, so they also work with no language server at all.
//!
//! Running: a lens command a language server advertised goes back to it as
//! `workspace/executeCommand`; well-known client-side commands map to Vix's
//! own actions (rust-analyzer's `runSingle` runs its cargo command through
//! the command pipeline, `debugSingle` builds it and debugs the artifact
//! (T821), `showReferences` opens the references list); any
//! other command is refused with a translated message.

#![cfg_attr(
    not(test),
    deny(
        clippy::arithmetic_side_effects,
        clippy::integer_division,
        clippy::modulo_arithmetic,
        clippy::as_conversions,
        clippy::indexing_slicing,
        clippy::string_slice
    )
)]

use crate::geo::{Geo, later};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::App;
use super::ide_parity::{ChoiceList, ChoicePurpose};

/// How long after the last edit a buffer's lenses are re-requested.
pub(crate) const LENS_DEBOUNCE: Duration = Duration::from_millis(500);

/// How many times an unsendable lens request (server still starting) is
/// retried, [`LENS_DEBOUNCE`] apart.
const LENS_RETRIES: u8 = 20;

/// A debounced "refresh is due" deadline.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Debounce {
    /// When the refresh becomes due; `None` when none is pending.
    due: Option<Instant>,
}

impl Debounce {
    /// Make a refresh due at `now` (keeping an earlier deadline).
    pub(crate) fn now(&mut self, now: Instant) {
        self.due = Some(self.due.map_or(now, |d| d.min(now)));
    }

    /// Push the deadline to `delay` after `now`: each call (each edit)
    /// restarts the wait, so a burst of typing makes one request.
    pub(crate) fn after(&mut self, now: Instant, delay: Duration) {
        self.due = Some(later(now, delay));
    }

    /// Whether a refresh is due at `now`; clears it if so.
    pub(crate) fn take(&mut self, now: Instant) -> bool {
        match self.due {
            Some(d) if d <= now => {
                self.due = None;
                true
            }
            _ => false,
        }
    }
}

/// What running a lens does.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum LensAction {
    /// A language server's lens command and its arguments.
    Lsp {
        /// The command id, e.g. `rust-analyzer.runSingle`.
        command: String,
        /// The command's arguments, verbatim.
        arguments: Value,
    },
    /// A local test-at-point lens: the shell command that runs the test.
    Test {
        /// The command line.
        command: String,
    },
}

/// One lens as shown: its line, title and what it does.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Lens {
    /// 0-based line it annotates.
    pub line: usize,
    /// Display title (server text with `$(icon)` markup removed).
    pub title: String,
    /// What running it does.
    pub action: LensAction,
}

/// One buffer's lens bookkeeping.
#[derive(Debug, Default)]
pub(crate) struct LensState {
    /// The language server's lenses that carry a command.
    lsp: Vec<Lens>,
    /// Lenses still to resolve: `(line, raw lens, resolve already asked)`.
    unresolved: Vec<(usize, Value, bool)>,
    /// Local "Run test" lenses.
    local: Vec<Lens>,
    /// When to recompute.
    refresh: Debounce,
    /// The buffer revision last seen, to notice edits.
    seen_rev: Option<u64>,
    /// Refreshes retried because no request could be sent yet.
    retries: u8,
}

impl LensState {
    /// Take a `codeLens/resolve` reply for the lens at `range`: drop its
    /// unresolved entry and add the resolved lens. A reply with no matching
    /// unresolved entry is a duplicate of an earlier reply (a refresh replaced
    /// the list while the first resolve was in flight, so the same lens was
    /// asked for twice) and is ignored; adding it would show the title twice.
    /// Returns whether the lens was added.
    fn resolved(&mut self, range: &Value, lens: Lens) -> bool {
        let before = self.unresolved.len();
        self.unresolved
            .retain(|(_, raw, _)| raw.get("range") != Some(range));
        if self.unresolved.len() == before {
            return false;
        }
        self.lsp.push(lens);
        true
    }

    /// The lenses to show, by line: the server's, plus a local one only on a
    /// line where the server put none.
    pub(crate) fn shown(&self) -> Vec<Lens> {
        let mut out = self.lsp.clone();
        out.extend(
            self.local
                .iter()
                .filter(|l| !self.lsp.iter().any(|s| s.line == l.line))
                .cloned(),
        );
        out.sort_by_key(|l| l.line);
        out
    }

    /// Note the buffer is at `rev`: the first sighting makes a refresh due
    /// now, a change restarts the debounce.
    pub(crate) fn observe(&mut self, rev: u64, now: Instant) {
        match self.seen_rev {
            None => self.refresh.now(now),
            Some(r) if r != rev => self.refresh.after(now, LENS_DEBOUNCE),
            Some(_) => {}
        }
        self.seen_rev = Some(rev);
    }
}

/// A server lens title for display: VS Code `$(icon)` markup removed and
/// whitespace tidied.
pub(crate) fn clean_title(title: &str) -> String {
    let mut out = String::with_capacity(title.len());
    let mut rest = title;
    while let Some(i) = rest.find("$(") {
        out.push_str(rest.get(..i).unwrap_or(""));
        let tail = rest.get(i..).unwrap_or("");
        let Some(j) = tail.find(')') else {
            rest = tail;
            break;
        };
        rest = rest.get(i.plus(j).plus(1)..).unwrap_or("");
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Quote `arg` for a POSIX shell when it needs it.
fn shell_quote(arg: &str) -> String {
    if !arg.is_empty()
        && arg
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:=@+,%".contains(c))
    {
        arg.to_string()
    } else {
        format!("'{}'", arg.replace('\'', r"'\''"))
    }
}

/// The shell command (and its directory) for a rust-analyzer `Runnable`
/// (the argument of `rust-analyzer.runSingle`): `cargo <cargoArgs>
/// <cargoExtraArgs> -- <executableArgs>` for a `cargo` runnable,
/// `<program> <args>` for a `shell` one.
pub(crate) fn runnable_command(runnable: &Value) -> Option<(String, Option<PathBuf>)> {
    let args = runnable.get("args")?;
    let strings = |key: &str| -> Vec<String> {
        args.get(key).and_then(Value::as_array).map_or_default(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(shell_quote)
                .collect()
        })
    };
    let dir = args
        .get("cwd")
        .or_else(|| args.get("workspaceRoot"))
        .and_then(Value::as_str)
        .map(PathBuf::from);
    let kind = runnable
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("cargo");
    let cmd = if kind == "shell" {
        let program = args.get("program").and_then(Value::as_str)?;
        let mut parts = vec![shell_quote(program)];
        parts.extend(strings("args"));
        parts.join(" ")
    } else {
        let program = args
            .get("overrideCargo")
            .and_then(Value::as_str)
            .unwrap_or("cargo");
        let mut parts = vec![shell_quote(program)];
        parts.extend(strings("cargoArgs"));
        parts.extend(strings("cargoExtraArgs"));
        let exe = strings("executableArgs");
        if !exe.is_empty() {
            parts.push("--".to_string());
            parts.extend(exe);
        }
        parts.join(" ")
    };
    Some((cmd, dir))
}

/// The build behind a rust-analyzer **Debug** lens (T821): its cargo
/// runnable rebuilt to compile without running and print JSON
/// (`cargo test --no-run …` for `test`/`bench`, `cargo build …` for
/// `run`), the `executableArgs` the program is then launched with, and the
/// directory to build and debug in. `None` for a shell runnable or another
/// cargo subcommand.
pub(crate) fn debug_runnable_build(
    runnable: &Value,
) -> Option<(String, Vec<String>, Option<PathBuf>)> {
    if runnable
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("cargo")
        != "cargo"
    {
        return None;
    }
    let args = runnable.get("args")?;
    let strings = |key: &str| -> Vec<String> {
        args.get(key).and_then(Value::as_array).map_or_default(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
    };
    let cargo_args = strings("cargoArgs");
    let (sub, rest) = cargo_args.split_first()?;
    let lead: &[&str] = match sub.as_str() {
        "test" => &["test", "--no-run"],
        "bench" => &["bench", "--no-run"],
        "run" => &["build"],
        _ => return None,
    };
    let program = args
        .get("overrideCargo")
        .and_then(Value::as_str)
        .unwrap_or("cargo");
    let mut parts = vec![shell_quote(program)];
    parts.extend(lead.iter().map(|s| (*s).to_string()));
    parts.extend(rest.iter().map(|s| shell_quote(s)));
    parts.extend(strings("cargoExtraArgs").iter().map(|s| shell_quote(s)));
    parts.push("--message-format=json".to_string());
    let dir = args
        .get("cwd")
        .or_else(|| args.get("workspaceRoot"))
        .and_then(Value::as_str)
        .map(PathBuf::from);
    Some((parts.join(" "), strings("executableArgs"), dir))
}

/// The locations of a `showReferences`-style lens command
/// (`[uri, position, locations]`), as `(path, line, character)`.
pub(crate) fn reference_locations(arguments: &Value) -> Vec<(PathBuf, u32, u32)> {
    arguments
        .get(2)
        .and_then(Value::as_array)
        .map_or_default(|locs| {
            locs.iter()
                .filter_map(|l| {
                    let uri = l.get("uri")?.as_str()?;
                    let start = l.get("range")?.get("start")?;
                    let line = u32::try_from(start.get("line")?.as_u64()?).ok()?;
                    let ch = u32::try_from(start.get("character")?.as_u64()?).ok()?;
                    Some((crate::lsp::uri_to_path(uri), line, ch))
                })
                .collect()
        })
}

impl App {
    /// Dispatch the code-lens actions. Returns `true` if handled.
    pub(super) fn run_code_lens_action(&mut self, action: &str) -> bool {
        match action {
            "lsp.code_lens" => self.choose_code_lens(false),
            "lsp.code_lens_run" => self.choose_code_lens(true),
            "view.code_lens" => self.toggle_code_lens(),
            _ => return false,
        }
        true
    }

    /// Turn lens rows on or off (the `code_lens` setting).
    fn toggle_code_lens(&mut self) {
        let on = !self.settings.language_features.code_lens;
        self.settings.language_features.code_lens = on;
        if on {
            let now = Instant::now();
            for st in self.code_lenses.values_mut() {
                st.refresh.now(now);
            }
        } else {
            for tab in &mut self.editor.tabs {
                tab.editor.clear_code_lenses();
            }
        }
        self.status = t!("status.code_lens", on = on).to_string();
    }

    /// Per-tick lens upkeep for the active buffer: notice edits, refresh
    /// when due, and resolve visible unresolved lenses. Called from
    /// [`App::tick`] after the language server is synced.
    pub(crate) fn poll_code_lens(&mut self) {
        if !self.settings.language_features.code_lens {
            return;
        }
        let Some((path, rev)) = self
            .editor
            .active_tab()
            .and_then(|t| Some((t.path.clone()?, t.editor.revision())))
        else {
            return;
        };
        let now = Instant::now();
        let due = {
            let st = self.code_lenses.entry(path.clone()).or_default();
            st.observe(rev, now);
            st.refresh.take(now)
        };
        if due {
            let local = self.local_test_lenses();
            if let Some(st) = self.code_lenses.get_mut(&path) {
                st.local = local;
            }
            // Not sent (the server has not opened the document yet, or offers
            // no lenses): try again after the debounce, a bounded number of
            // times so a server without lenses is not asked forever.
            if self.lsp.handles(&path)
                && !self.lsp.refresh_code_lens(&path)
                && let Some(st) = self.code_lenses.get_mut(&path)
                && st.retries < LENS_RETRIES
            {
                st.retries = st.retries.plus(1);
                st.refresh.after(now, LENS_DEBOUNCE);
            }
            self.apply_code_lenses(&path);
        }
        self.resolve_visible_lenses(&path);
    }

    /// Make the lenses of `path` due for a refresh now (after a save).
    pub(crate) fn code_lens_saved(&mut self, path: &Path) {
        if let Some(st) = self.code_lenses.get_mut(path) {
            st.refresh.now(Instant::now());
        }
    }

    /// Handle the lens events of the language server.
    pub(crate) fn on_code_lens_event(&mut self, event: crate::lsp::LspEvent) {
        match event {
            crate::lsp::LspEvent::CodeLensUpdate {
                path,
                lenses,
                unresolved,
            } => {
                let st = self.code_lenses.entry(path.clone()).or_default();
                st.lsp = lenses.into_iter().map(lsp_lens).collect();
                st.unresolved = unresolved
                    .into_iter()
                    .map(|(line, raw)| (usize::try_from(line).unwrap_or(usize::MAX), raw, false))
                    .collect();
                self.apply_code_lenses(&path);
            }
            crate::lsp::LspEvent::CodeLensResolved { path, lens, range } => {
                let Some(st) = self.code_lenses.get_mut(&path) else {
                    return;
                };
                if st.resolved(&range, lsp_lens(lens)) {
                    self.apply_code_lenses(&path);
                }
            }
            crate::lsp::LspEvent::CodeLensRefresh => {
                let now = Instant::now();
                for st in self.code_lenses.values_mut() {
                    st.refresh.now(now);
                }
            }
            _ => {}
        }
    }

    /// Ask the server to resolve the unresolved lenses of `path` whose lines
    /// are on screen, once each.
    fn resolve_visible_lenses(&mut self, path: &Path) {
        let Some(st) = self.code_lenses.get(path) else {
            return;
        };
        if st.unresolved.iter().all(|u| u.2) || !self.lsp.resolves_code_lens(path) {
            return;
        }
        let top = self.editor.top_visible_line();
        let bottom = top.plus(usize::from(self.layout.editor.height));
        let wanted: Vec<Value> = st
            .unresolved
            .iter()
            .filter(|(line, _, asked)| !asked && (top..bottom).contains(line))
            .map(|(_, raw, _)| raw.clone())
            .collect();
        for raw in &wanted {
            self.lsp.resolve_code_lens(path, raw);
        }
        if let Some(st) = self.code_lenses.get_mut(path) {
            for u in &mut st.unresolved {
                if wanted.contains(&u.1) {
                    u.2 = true;
                }
            }
        }
    }

    /// Push the shown lenses of `path` to its tab's editor.
    fn apply_code_lenses(&mut self, path: &Path) {
        let rows: Vec<(usize, String)> = self
            .code_lenses
            .get(path)
            .map_or_default(|st| st.shown().into_iter().map(|l| (l.line, l.title)).collect());
        let on = self.settings.language_features.code_lens;
        if let Some(tab) = self
            .editor
            .tabs
            .iter_mut()
            .find(|t| t.path.as_deref() == Some(path))
        {
            if on {
                tab.editor.set_code_lenses(rows);
            } else {
                tab.editor.clear_code_lenses();
            }
        }
    }

    /// Local "Run test" lenses for the active buffer, from test-at-point.
    fn local_test_lenses(&self) -> Vec<Lens> {
        let Some(tab) = self.editor.active_tab() else {
            return Vec::new();
        };
        let Some(path) = tab.path.as_ref() else {
            return Vec::new();
        };
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        // No test syntax for this kind of file: don't copy its text (T749).
        if !crate::tasks::test_at_point::knows_tests_in(ext) {
            return Vec::new();
        }
        let rel = self
            .path_under_root(path)
            .as_deref()
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        let text = tab.text();
        let lines: Vec<&str> = text.lines().collect();
        let title = t!("ui.code_lens_run_test").to_string();
        crate::tasks::test_at_point::tests_in_file(
            ext,
            &rel,
            &lines,
            crate::tasks::test_at_point::TestFrameworkHint::Unknown,
        )
        .into_iter()
        .map(|(line, m)| Lens {
            line,
            title: title.clone(),
            action: LensAction::Test { command: m.command },
        })
        .collect()
    }

    /// The active buffer's shown lenses.
    fn active_lenses(&self) -> Vec<Lens> {
        self.active_path()
            .and_then(|p| self.code_lenses.get(&p))
            .map_or_default(LensState::shown)
    }

    /// `lsp.code_lens` (`on_line` false): pick from every lens in the file,
    /// starting at the cursor's. `lsp.code_lens_run` (`on_line` true): run the
    /// cursor line's lens, or pick when it has several. With nothing shown
    /// yet and a language server, the file's lenses are requested and the
    /// reply opens the list.
    fn choose_code_lens(&mut self, on_line: bool) {
        let cursor = self.editor.cursor_line();
        let mut lenses = self.active_lenses();
        if on_line {
            lenses.retain(|l| l.line == cursor);
            match lenses.len() {
                0 => self.status = t!("status.code_lens_none_here").to_string(),
                _ => match lenses.first() {
                    Some(only) if lenses.len() == 1 => self.run_lens(only),
                    _ => self.open_lens_choice(lenses, cursor),
                },
            }
            return;
        }
        if !lenses.is_empty() {
            self.open_lens_choice(lenses, cursor);
        } else if let Some(path) = self.active_path()
            && self.lsp.handles(&path)
        {
            self.lsp.request_code_lens(&path);
        } else {
            self.status = t!("status.code_lens_none").to_string();
        }
    }

    /// The reply to an explicit `lsp.code_lens` request: list the lenses.
    pub(super) fn on_code_lenses(&mut self, lenses: Vec<crate::lsp_core::message::CodeLens>) {
        if lenses.is_empty() {
            self.status = t!("status.code_lens_none").to_string();
            return;
        }
        let mut lenses: Vec<Lens> = lenses.into_iter().map(lsp_lens).collect();
        lenses.sort_by_key(|l| l.line);
        let cursor = self.editor.cursor_line();
        self.open_lens_choice(lenses, cursor);
    }

    /// Open the pick-one list over `lenses` (sorted by line), each row led by
    /// its 1-based line, starting on the first lens at or after `cursor`.
    fn open_lens_choice(&mut self, lenses: Vec<Lens>, cursor: usize) {
        let rows = lenses
            .iter()
            .map(|l| format!("{:>5}  {}", l.line.plus(1), l.title))
            .collect();
        let selected = lenses
            .iter()
            .position(|l| l.line >= cursor)
            .unwrap_or(lenses.len().minus(1));
        self.choice_list = Some(ChoiceList {
            panel: vix_choice_list::Panel::new(
                t!("menu.item.lsp.code_lens").to_string(),
                t!("ui.run_config_hint").to_string(),
                rows,
            )
            .with_selected(selected),
            purpose: ChoicePurpose::CodeLens { lenses },
        });
    }

    /// Run one lens.
    pub(super) fn run_lens(&mut self, lens: &Lens) {
        // A test command runs the workspace's code (T714).
        if self.remote_trust_blocks("lsp.code_lens_run") {
            return;
        }
        match &lens.action {
            LensAction::Test { command } => {
                self.start_test_run(command, super::test_panel::TestRunMode::Merge);
                self.status = t!("status.lens_run", title = lens.title).to_string();
            }
            LensAction::Lsp { command, arguments } => {
                self.run_lsp_lens_command(&lens.title, command, arguments);
            }
        }
    }

    /// Run a language server's lens command: Vix's own action for a
    /// well-known client-side command, `workspace/executeCommand` for one the
    /// server advertised, otherwise a refusal.
    fn run_lsp_lens_command(&mut self, title: &str, command: &str, arguments: &Value) {
        match command {
            "rust-analyzer.runSingle" | "rust-analyzer.run" => {
                if let Some((cmd, dir)) = arguments.get(0).and_then(runnable_command) {
                    let dir = dir
                        .filter(|d| crate::authority::current().is_dir(d))
                        .unwrap_or_else(|| self.root.clone());
                    self.run_command_in(&dir, &cmd);
                    self.status = t!("status.lens_run", title = title).to_string();
                    return;
                }
            }
            "rust-analyzer.debugSingle" | "rust-analyzer.debug" => {
                if let Some((build, exe_args, dir)) =
                    arguments.get(0).and_then(debug_runnable_build)
                {
                    let dir = dir
                        .filter(|d| crate::authority::current().is_dir(d))
                        .unwrap_or_else(|| self.root.clone());
                    self.debug_cargo_runnable(title, &dir, &build, exe_args);
                    return;
                }
            }
            "rust-analyzer.showReferences" | "editor.action.showReferences" => {
                let locs = reference_locations(arguments);
                if !locs.is_empty() {
                    self.show_references(&locs);
                    return;
                }
            }
            _ => {}
        }
        if let Some(path) = self.active_path()
            && self.lsp.executes_command(&path, command)
        {
            self.lsp.execute_command(&path, command, arguments);
            self.status = t!("status.lens_run", title = title).to_string();
            return;
        }
        self.status = t!("status.code_lens_unsupported", command = command).to_string();
    }
}

/// A language server lens as shown.
fn lsp_lens((line, title, command, arguments): crate::lsp_core::message::CodeLens) -> Lens {
    Lens {
        line: usize::try_from(line).unwrap_or(usize::MAX),
        title: clean_title(&title),
        action: LensAction::Lsp { command, arguments },
    }
}

/// The per-buffer lens bookkeeping, keyed by file path.
pub(crate) type LensMap = HashMap<PathBuf, LensState>;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn debounce_waits_for_quiet_and_restarts_on_each_edit() {
        let t0 = Instant::now();
        let mut st = LensState::default();
        st.observe(1, t0);
        assert!(st.refresh.take(t0), "first sighting refreshes at once");
        assert!(!st.refresh.take(t0), "only once");
        st.observe(1, t0);
        assert!(!st.refresh.take(t0 + LENS_DEBOUNCE), "no edit, no refresh");
        // An edit, then another 300ms later: due 500ms after the last one.
        st.observe(2, t0);
        st.observe(3, t0 + Duration::from_millis(300));
        assert!(!st.refresh.take(t0 + LENS_DEBOUNCE));
        assert!(st.refresh.take(t0 + Duration::from_millis(800)));
    }

    #[test]
    fn a_save_or_server_refresh_is_due_immediately() {
        let t0 = Instant::now();
        let mut d = Debounce::default();
        d.after(t0, LENS_DEBOUNCE);
        d.now(t0);
        assert!(d.take(t0), "now() overrides a pending debounce");
    }

    #[test]
    fn local_lenses_yield_to_server_lenses_on_the_same_line() {
        let lsp = |line, title: &str| Lens {
            line,
            title: title.into(),
            action: LensAction::Lsp {
                command: "c".into(),
                arguments: json!([]),
            },
        };
        let local = |line| Lens {
            line,
            title: "Run test".into(),
            action: LensAction::Test {
                command: "cargo test".into(),
            },
        };
        let st = LensState {
            lsp: vec![lsp(4, "Run"), lsp(1, "2 references")],
            local: vec![local(4), local(9)],
            ..LensState::default()
        };
        let shown: Vec<(usize, String)> =
            st.shown().into_iter().map(|l| (l.line, l.title)).collect();
        assert_eq!(
            shown,
            vec![
                (1, "2 references".to_string()),
                (4, "Run".to_string()),
                (9, "Run test".to_string())
            ]
        );
    }

    #[test]
    fn a_duplicate_resolve_reply_does_not_duplicate_the_lens() {
        let range = json!({"start": {"line": 1, "character": 0}});
        let lens = || Lens {
            line: 1,
            title: "2 references".into(),
            action: LensAction::Lsp {
                command: "c".into(),
                arguments: json!([]),
            },
        };
        let mut st = LensState {
            unresolved: vec![(1, json!({"range": range}), true)],
            ..LensState::default()
        };
        assert!(st.resolved(&range, lens()));
        // The second reply for the same lens (a refresh re-asked it).
        assert!(!st.resolved(&range, lens()));
        assert_eq!(st.shown().len(), 1);
    }

    #[test]
    fn titles_lose_icon_markup() {
        assert_eq!(clean_title("$(play) Run Test"), "Run Test");
        assert_eq!(clean_title("▶\u{fe0e} Run "), "▶\u{fe0e} Run");
        assert_eq!(clean_title("odd $(unclosed"), "odd $(unclosed");
    }

    #[test]
    fn rust_analyzer_runnables_become_cargo_commands() {
        let r = json!({
            "label": "test tests::it_works",
            "kind": "cargo",
            "args": {
                "workspaceRoot": "/w",
                "cargoArgs": ["test", "--package", "demo", "--lib"],
                "executableArgs": ["tests::it_works", "--exact", "--nocapture"]
            }
        });
        let (cmd, dir) = runnable_command(&r).unwrap();
        assert_eq!(
            cmd,
            "cargo test --package demo --lib -- tests::it_works --exact --nocapture"
        );
        assert_eq!(dir, Some(PathBuf::from("/w")));
        let shell = json!({"kind": "shell", "args": {"program": "npm", "args": ["run", "a b"]}});
        assert_eq!(runnable_command(&shell).unwrap().0, "npm run 'a b'");
        assert_eq!(runnable_command(&json!({})), None);
    }

    #[test]
    fn a_debug_lens_without_an_rs_adapter_builds_nothing() {
        let s = crate::test_scratch::Scratch::new("t821-lens");
        let mut app = crate::app::cov4::app_at(s.path());
        let args = serde_json::json!([{
            "kind": "cargo",
            "args": {"cargoArgs": ["test"], "workspaceRoot": s.path().to_string_lossy()}
        }]);
        app.run_lsp_lens_command("Debug", "rust-analyzer.debugSingle", &args);
        assert_eq!(app.status, t!("status.debug_no_adapter").to_string());
        assert!(app.running_command.is_none());
    }

    #[test]
    fn rust_analyzer_debug_runnables_become_no_run_builds() {
        let r = json!({
            "kind": "cargo",
            "args": {
                "workspaceRoot": "/w",
                "cwd": "/w/demo",
                "cargoArgs": ["test", "--package", "demo", "--lib"],
                "executableArgs": ["tests::it_works", "--exact"]
            }
        });
        let (cmd, exe, dir) = debug_runnable_build(&r).unwrap();
        assert_eq!(
            cmd,
            "cargo test --no-run --package demo --lib --message-format=json"
        );
        assert_eq!(exe, ["tests::it_works", "--exact"]);
        assert_eq!(dir, Some(PathBuf::from("/w/demo")));
        let run = json!({"args": {"cargoArgs": ["run", "--bin", "a b"], "cargoExtraArgs": ["-q"]}});
        assert_eq!(
            debug_runnable_build(&run).unwrap().0,
            "cargo build --bin 'a b' -q --message-format=json"
        );
        let bench = json!({"args": {"cargoArgs": ["bench"]}});
        assert_eq!(
            debug_runnable_build(&bench).unwrap().0,
            "cargo bench --no-run --message-format=json"
        );
        assert_eq!(
            debug_runnable_build(&json!({"args": {"cargoArgs": ["check"]}})),
            None
        );
        assert_eq!(
            debug_runnable_build(&json!({"args": {"cargoArgs": []}})),
            None
        );
        assert_eq!(
            debug_runnable_build(&json!({"kind": "shell", "args": {}})),
            None
        );
    }

    #[test]
    fn show_references_arguments_parse() {
        let args = json!(["file:///a.rs", {"line": 0, "character": 0}, [
            {"uri": "file:///b.rs", "range": {"start": {"line": 4, "character": 2},
                                              "end": {"line": 4, "character": 5}}}
        ]]);
        assert_eq!(
            reference_locations(&args),
            vec![(PathBuf::from("/b.rs"), 4, 2)]
        );
    }

    #[test]
    fn run_lsp_lens_command_handles_rust_analyzer_run_single() {
        let dir =
            vix_fileops::user_dirs::temp_dir().join(format!("vix-cl-run-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut app = crate::app::App::new(dir.clone(), crate::settings::Settings::default());
        let args = json!([{
            "label": "test_one",
            "kind": "shell",
            "args": {
                "program": "true",
                "args": []
            }
        }]);
        app.run_lsp_lens_command("Run One", "rust-analyzer.runSingle", &args);
        assert_eq!(
            app.status,
            t!("status.lens_run", title = "Run One").to_string()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Under a symlinked workspace root the tab holds the file's canonical
    /// path; the "Run test" lens still names it relative to the root.
    #[cfg(unix)]
    #[test]
    fn local_test_lenses_name_the_file_relative_to_a_symlinked_root() {
        let real = crate::test_scratch::Scratch::new("lens-real");
        let holder = crate::test_scratch::Scratch::new("lens-link");
        let link = holder.path().join("ws");
        std::os::unix::fs::symlink(real.path(), &link).unwrap();
        std::fs::create_dir_all(real.path().join("tests")).unwrap();
        std::fs::write(
            real.path().join("tests/test_a.py"),
            "def test_one():\n    assert True\n",
        )
        .unwrap();
        let mut app = crate::app::cov4::app_at(&link);
        app.open_path(&link.join("tests/test_a.py"), false);
        let lenses = app.local_test_lenses();
        let Some(Lens {
            action: LensAction::Test { command },
            ..
        }) = lenses.first()
        else {
            panic!("a Run test lens: {lenses:?}");
        };
        let real_text = real.path().to_string_lossy().into_owned();
        assert!(command.contains("tests/test_a.py"), "{command}");
        assert!(!command.contains(&real_text), "{command}");
    }

    #[test]
    fn k4_code_lens_edge_branches() {
        let dir = crate::app::cov4::temp("k4-codelens");
        let mut app = crate::app::cov4::app_at(&dir);

        // toggle_code_lens turning ON when code_lenses already has an entry -> L284
        app.code_lenses
            .insert(dir.join("a.rs"), LensState::default());
        app.settings.language_features.code_lens = false;
        app.toggle_code_lens();
        assert!(app.settings.language_features.code_lens);

        // resolve_visible_lenses for an unknown path -> L379
        app.resolve_visible_lenses(&dir.join("unknown.rs"));

        // apply_code_lenses for a path not open in tabs -> L422
        app.apply_code_lenses(&dir.join("unknown.rs"));

        // local_test_lenses on untitled tab (path==None) and with no active tab -> L428, L431
        app.editor.new_tab_with_content("fn main() {}\n");
        assert_eq!(app.local_test_lenses().len(), 0);
        app.editor.tabs.clear();
        assert_eq!(app.local_test_lenses().len(), 0);

        // run_lsp_lens_command with workspaceRoot dir field -> L557
        let args = json!([{
            "label": "test_dir",
            "kind": "shell",
            "args": {
                "program": "true",
                "args": [],
                "workspaceRoot": dir.to_string_lossy()
            }
        }]);
        app.run_lsp_lens_command("Run Dir", "rust-analyzer.runSingle", &args);

        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod cov_r3;

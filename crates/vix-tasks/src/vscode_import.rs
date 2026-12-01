//! Importing VS Code's `.vscode/tasks.json` and `.vscode/launch.json`
//! (T821) into `.vix/run.toml`: a documented subset of fields becomes
//! [`RunConfig`](crate::run_config::RunConfig)s and [`DebugTarget`](crate::debug_target::DebugTarget)s, and everything that could not come
//! across is listed as an [`Issue`](crate::vscode_import::Issue) for the host's preview, so nothing is
//! saved before the user has seen what was dropped.
//!
//! The subset (see `crates/vix-tasks/spec`): tasks of type `shell` or
//! `process` with `label`, `command`, `args`, `options.cwd`,
//! `options.env`, `dependsOn`; launch configurations with `request`
//! `launch` and `name`, `type`, `program`, `args`, `cwd`, `env`,
//! `preLaunchTask`. `${workspaceFolder}` is resolved; other variables are
//! kept as written and listed.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use serde_json::{Map, Value};

use crate::debug_target::DebugTarget;
use crate::run_config::{RunConfig, posix_quote};

/// Which source file an issue is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// `.vscode/tasks.json`.
    Tasks,
    /// `.vscode/launch.json`.
    Launch,
}

impl Source {
    /// The file's path relative to the project root.
    #[must_use]
    pub fn path(self) -> &'static str {
        match self {
            Self::Tasks => ".vscode/tasks.json",
            Self::Launch => ".vscode/launch.json",
        }
    }
}

/// Something the import could not carry over as written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Issue {
    /// The file is not valid JSON (with comments) of the expected shape.
    Parse {
        /// Which file.
        source: Source,
        /// The parser's message.
        error: String,
    },
    /// A `${…}` variable other than `${workspaceFolder}`: imported as written.
    UnresolvedVariable {
        /// The task or configuration.
        item: String,
        /// The variable, `${…}` included.
        variable: String,
    },
    /// A task whose `type` an extension provides: skipped.
    ExtensionTaskType {
        /// The task.
        item: String,
        /// Its `type`.
        kind: String,
    },
    /// A field outside the supported subset: ignored.
    UnsupportedField {
        /// The task or configuration (or the file, for a top-level field).
        item: String,
        /// The field name (`options.shell` for a nested one).
        field: String,
    },
    /// A launch configuration whose `request` is not `launch`: skipped.
    UnsupportedRequest {
        /// The configuration.
        item: String,
        /// Its `request`.
        request: String,
    },
    /// A required field is missing or not a string: skipped.
    Missing {
        /// The task or configuration (empty when it has no name either).
        item: String,
        /// The missing field.
        field: String,
    },
    /// The name is already in `run.toml`, or repeated in the source: skipped.
    Exists {
        /// The name.
        item: String,
    },
    /// A launch `type` no configured debug adapter has as its id.
    UnknownAdapter {
        /// The configuration.
        item: String,
        /// The adapter id.
        adapter: String,
    },
    /// A `dependsOn` or `preLaunchTask` naming a task that is not imported:
    /// dropped.
    DroppedDependency {
        /// The task or configuration.
        item: String,
        /// The dependency.
        name: String,
    },
}

/// What an import would add, and what it could not.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Preview {
    /// Run configurations from `tasks.json`.
    pub configs: Vec<RunConfig>,
    /// Debug targets from `launch.json`.
    pub targets: Vec<DebugTarget>,
    /// Everything dropped, ignored or left unresolved, in source order.
    pub issues: Vec<Issue>,
}

impl Preview {
    /// Whether there is nothing to save.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.configs.is_empty() && self.targets.is_empty()
    }
}

/// The task fields that come across.
const TASK_FIELDS: &[&str] = &["label", "type", "command", "args", "options", "dependsOn"];
/// The launch-configuration fields that come across.
const LAUNCH_FIELDS: &[&str] = &[
    "name",
    "type",
    "request",
    "program",
    "args",
    "cwd",
    "env",
    "preLaunchTask",
];

/// Build the preview from the two files' text (`None`: the file is absent).
/// `existing_configs`/`existing_targets` are the names already in
/// `run.toml`; `adapters` the configured debug adapters' ids.
#[must_use]
pub fn preview(
    tasks_json: Option<&str>,
    launch_json: Option<&str>,
    existing_configs: &[String],
    existing_targets: &[String],
    adapters: &[String],
) -> Preview {
    let mut out = Preview::default();
    let mut task_names: BTreeSet<String> = existing_configs.iter().cloned().collect();
    // Dependencies are checked once every task is known.
    let mut deps: Vec<(usize, Vec<String>)> = Vec::new();
    if let Some(text) = tasks_json {
        match parse_jsonc(text) {
            Ok(root) => {
                top_level(&root, Source::Tasks, &["version", "tasks"], &mut out.issues);
                for task in root
                    .get("tasks")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    if let Some((cfg, d)) = import_task(task, &mut task_names, &mut out.issues) {
                        if !d.is_empty() {
                            deps.push((out.configs.len(), d));
                        }
                        out.configs.push(cfg);
                    }
                }
            }
            Err(error) => out.issues.push(Issue::Parse {
                source: Source::Tasks,
                error,
            }),
        }
    }
    for (i, d) in deps {
        let Some(cfg) = out.configs.get_mut(i) else {
            continue;
        };
        let (kept, dropped): (Vec<String>, Vec<String>) =
            d.into_iter().partition(|n| task_names.contains(n));
        for name in dropped {
            out.issues.push(Issue::DroppedDependency {
                item: cfg.name.clone(),
                name,
            });
        }
        if cfg.command.is_some() {
            cfg.before = kept;
        } else {
            cfg.compound = kept;
        }
    }
    // A dependency-only task whose dependencies were all dropped is empty.
    out.configs.retain(|c| {
        let keep = c.command.is_some() || !c.compound.is_empty();
        if !keep {
            out.issues.push(Issue::Missing {
                item: c.name.clone(),
                field: "command".to_string(),
            });
        }
        keep
    });
    task_names = existing_configs.iter().cloned().collect();
    task_names.extend(out.configs.iter().map(|c| c.name.clone()));
    if let Some(text) = launch_json {
        match parse_jsonc(text) {
            Ok(root) => {
                top_level(
                    &root,
                    Source::Launch,
                    &["version", "configurations"],
                    &mut out.issues,
                );
                let mut names: BTreeSet<String> = existing_targets.iter().cloned().collect();
                for cfg in root
                    .get("configurations")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    if let Some(t) =
                        import_launch(cfg, &mut names, &task_names, adapters, &mut out.issues)
                    {
                        out.targets.push(t);
                    }
                }
            }
            Err(error) => out.issues.push(Issue::Parse {
                source: Source::Launch,
                error,
            }),
        }
    }
    out
}

/// Parse JSON with comments and trailing commas into an object.
fn parse_jsonc(text: &str) -> Result<Map<String, Value>, String> {
    match serde_json::from_str::<Value>(&strip_jsonc(text)) {
        Ok(Value::Object(m)) => Ok(m),
        Ok(_) => Err("not a JSON object".to_string()),
        Err(e) => Err(e.to_string()),
    }
}

/// List the top-level fields of `root` outside `known`.
fn top_level(root: &Map<String, Value>, source: Source, known: &[&str], issues: &mut Vec<Issue>) {
    for key in root.keys().filter(|k| !known.contains(&k.as_str())) {
        issues.push(Issue::UnsupportedField {
            item: source.path().to_string(),
            field: key.clone(),
        });
    }
}

/// One `tasks.json` task as a configuration (its `dependsOn` returned
/// separately), or `None` when it is skipped.
fn import_task(
    task: &Value,
    names: &mut BTreeSet<String>,
    issues: &mut Vec<Issue>,
) -> Option<(RunConfig, Vec<String>)> {
    let obj = task.as_object()?;
    let Some(name) = str_field(obj, "label") else {
        issues.push(Issue::Missing {
            item: String::new(),
            field: "label".to_string(),
        });
        return None;
    };
    let kind = str_field(obj, "type").unwrap_or_else(|| "process".to_string());
    if kind != "shell" && kind != "process" {
        issues.push(Issue::ExtensionTaskType { item: name, kind });
        return None;
    }
    if !names.insert(name.clone()) {
        issues.push(Issue::Exists { item: name });
        return None;
    }
    unsupported(obj, TASK_FIELDS, &name, "", issues);
    let mut cfg = RunConfig {
        name: name.clone(),
        ..RunConfig::default()
    };
    if let Some(command) = str_field(obj, "command") {
        let mut line = resolve(&command, &name, issues);
        for arg in obj
            .get("args")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            match arg.as_str() {
                Some(a) => {
                    let a = resolve(a, &name, issues);
                    line.push(' ');
                    line.push_str(&shell_word(&a));
                }
                None => issues.push(Issue::UnsupportedField {
                    item: name.clone(),
                    field: "args".to_string(),
                }),
            }
        }
        cfg.command = Some(line);
    }
    if let Some(options) = obj.get("options").and_then(Value::as_object) {
        unsupported(options, &["cwd", "env"], &name, "options.", issues);
        cfg.cwd = str_field(options, "cwd").map(|c| resolve_path(&c, &name, issues));
        cfg.env = env_field(options, &name, issues);
    }
    let deps: Vec<String> = match obj.get("dependsOn") {
        Some(Value::String(s)) => vec![s.clone()],
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    };
    if cfg.command.is_none() && deps.is_empty() {
        names.remove(&name);
        issues.push(Issue::Missing {
            item: name,
            field: "command".to_string(),
        });
        return None;
    }
    Some((cfg, deps))
}

/// One `launch.json` configuration as a debug target, or `None` when it
/// is skipped.
fn import_launch(
    cfg: &Value,
    names: &mut BTreeSet<String>,
    tasks: &BTreeSet<String>,
    adapters: &[String],
    issues: &mut Vec<Issue>,
) -> Option<DebugTarget> {
    let obj = cfg.as_object()?;
    let Some(name) = str_field(obj, "name") else {
        issues.push(Issue::Missing {
            item: String::new(),
            field: "name".to_string(),
        });
        return None;
    };
    let request = str_field(obj, "request").unwrap_or_default();
    if request != "launch" {
        issues.push(Issue::UnsupportedRequest {
            item: name,
            request,
        });
        return None;
    }
    let Some(kind) = str_field(obj, "type") else {
        issues.push(Issue::Missing {
            item: name,
            field: "type".to_string(),
        });
        return None;
    };
    let Some(program) = str_field(obj, "program") else {
        unsupported(obj, LAUNCH_FIELDS, &name, "", issues);
        issues.push(Issue::Missing {
            item: name,
            field: "program".to_string(),
        });
        return None;
    };
    if !names.insert(name.clone()) {
        issues.push(Issue::Exists { item: name });
        return None;
    }
    unsupported(obj, LAUNCH_FIELDS, &name, "", issues);
    let adapter = if kind == "python" {
        "debugpy".to_string()
    } else {
        kind
    };
    if !adapters.contains(&adapter) {
        issues.push(Issue::UnknownAdapter {
            item: name.clone(),
            adapter: adapter.clone(),
        });
    }
    let args = obj
        .get("args")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(|a| resolve(a, &name, issues))
        .collect();
    let mut before = Vec::new();
    if let Some(task) = str_field(obj, "preLaunchTask") {
        if tasks.contains(&task) {
            before.push(task);
        } else {
            issues.push(Issue::DroppedDependency {
                item: name.clone(),
                name: task,
            });
        }
    }
    Some(DebugTarget {
        program: resolve_path(&program, &name, issues),
        cwd: str_field(obj, "cwd").map(|c| resolve_path(&c, &name, issues)),
        env: env_field(obj, &name, issues),
        args,
        adapter,
        before,
        name,
    })
}

/// A non-empty string field.
fn str_field(obj: &Map<String, Value>, key: &str) -> Option<String> {
    obj.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
}

/// An `env` object's string values, variables resolved.
fn env_field(
    obj: &Map<String, Value>,
    item: &str,
    issues: &mut Vec<Issue>,
) -> BTreeMap<String, String> {
    obj.get("env")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| v.as_str().map(|v| (k.clone(), resolve(v, item, issues))))
        .collect()
}

/// List `obj`'s fields outside `known` (named with `prefix`).
fn unsupported(
    obj: &Map<String, Value>,
    known: &[&str],
    item: &str,
    prefix: &str,
    issues: &mut Vec<Issue>,
) {
    for key in obj.keys().filter(|k| !known.contains(&k.as_str())) {
        issues.push(Issue::UnsupportedField {
            item: item.to_string(),
            field: format!("{prefix}{key}"),
        });
    }
}

/// Resolve `${workspaceFolder}` (and `${workspaceRoot}`) in `text` to
/// `.`, listing every other variable.
fn resolve(text: &str, item: &str, issues: &mut Vec<Issue>) -> String {
    let resolved = text
        .replace("${workspaceFolder}", ".")
        .replace("${workspaceRoot}", ".");
    note_variables(&resolved, item, issues);
    resolved
}

/// [`resolve`] for a path relative to the project root: a leading
/// `${workspaceFolder}/` is dropped, a bare one is `.`.
fn resolve_path(text: &str, item: &str, issues: &mut Vec<Issue>) -> String {
    let mut t = text;
    for var in ["${workspaceFolder}", "${workspaceRoot}"] {
        if let Some(rest) = t.strip_prefix(var) {
            t = rest.trim_start_matches(['/', '\\']);
            if t.is_empty() {
                t = ".";
            }
            break;
        }
    }
    resolve(t, item, issues)
}

/// List each `${…}` left in `text`.
fn note_variables(text: &str, item: &str, issues: &mut Vec<Issue>) {
    let mut rest = text;
    while let Some(start) = rest.find("${") {
        let Some(tail) = rest.get(start..) else {
            break;
        };
        let Some(end) = tail.find('}') else {
            break;
        };
        let Some(var) = tail.get(..=end) else {
            break;
        };
        let issue = Issue::UnresolvedVariable {
            item: item.to_string(),
            variable: var.to_string(),
        };
        if !issues.contains(&issue) {
            issues.push(issue);
        }
        let Some(next) = tail.get(end.saturating_add(1)..) else {
            break;
        };
        rest = next;
    }
}

/// `arg` as one POSIX shell word: as written when it is plain, else quoted.
fn shell_word(arg: &str) -> String {
    let plain = !arg.is_empty()
        && arg
            .chars()
            .all(|c| c.is_alphanumeric() || "-_./=:,+@%".contains(c));
    if plain {
        arg.to_string()
    } else {
        posix_quote(arg)
    }
}

/// The TOML that saving the preview appends to `run.toml`.
#[must_use]
pub fn render(preview: &Preview) -> String {
    let mut s = String::new();
    s.push_str("# Imported from .vscode/tasks.json and .vscode/launch.json (T821).\n");
    for c in &preview.configs {
        s.push_str("\n[[config]]\n");
        line(&mut s, "name", &c.name);
        if let Some(cmd) = &c.command {
            line(&mut s, "command", cmd);
        }
        if let Some(cwd) = &c.cwd {
            line(&mut s, "cwd", cwd);
        }
        env_line(&mut s, &c.env);
        list_line(&mut s, "before", &c.before);
        list_line(&mut s, "compound", &c.compound);
    }
    for t in &preview.targets {
        s.push_str("\n[[debug]]\n");
        line(&mut s, "name", &t.name);
        line(&mut s, "adapter", &t.adapter);
        list_line(&mut s, "before", &t.before);
        line(&mut s, "program", &t.program);
        list_line(&mut s, "args", &t.args);
        if let Some(cwd) = &t.cwd {
            line(&mut s, "cwd", cwd);
        }
        env_line(&mut s, &t.env);
    }
    s
}

/// A TOML string literal.
fn toml_str(s: &str) -> String {
    toml::Value::String(s.to_string()).to_string()
}

/// `key = "value"`.
fn line(s: &mut String, key: &str, value: &str) {
    let _ = writeln!(s, "{key} = {}", toml_str(value));
}

/// `key = ["a", "b"]`, or nothing for an empty list.
fn list_line(s: &mut String, key: &str, values: &[String]) {
    if values.is_empty() {
        return;
    }
    let items: Vec<String> = values.iter().map(|v| toml_str(v)).collect();
    let _ = writeln!(s, "{key} = [{}]", items.join(", "));
}

/// `env = { K = "v" }`, or nothing for no variables.
fn env_line(s: &mut String, env: &BTreeMap<String, String>) {
    if env.is_empty() {
        return;
    }
    let items: Vec<String> = env
        .iter()
        .map(|(k, v)| {
            let bare = !k.is_empty()
                && k.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
            let key = if bare { k.clone() } else { toml_str(k) };
            format!("{key} = {}", toml_str(v))
        })
        .collect();
    let _ = writeln!(s, "env = {{ {} }}", items.join(", "));
}

/// JSON with comments to JSON: `//` and `/* */` comments and commas before
/// a closing `]` or `}` are dropped; strings are left alone.
#[must_use]
pub fn strip_jsonc(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut in_string = false;
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            if c == '\\' {
                if let Some(n) = chars.next() {
                    out.push(n);
                }
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        match (c, chars.peek()) {
            ('"', _) => {
                in_string = true;
                out.push(c);
            }
            ('/', Some('/')) => {
                for n in chars.by_ref() {
                    if n == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            }
            ('/', Some('*')) => {
                chars.next();
                let mut prev = ' ';
                for n in chars.by_ref() {
                    if n == '\n' {
                        out.push('\n');
                    }
                    if prev == '*' && n == '/' {
                        break;
                    }
                    prev = n;
                }
            }
            _ => out.push(c),
        }
    }
    drop_trailing_commas(&out)
}

/// Remove each `,` that (after whitespace) closes an array or object,
/// outside strings.
fn drop_trailing_commas(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_string = false;
    let mut escaped = false;
    for (i, c) in text.char_indices() {
        if in_string {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        if c == '"' {
            in_string = true;
        }
        if c == ',' {
            let after = text.get(i.saturating_add(1)..).unwrap_or_default();
            if after.trim_start().starts_with([']', '}']) {
                continue;
            }
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{debug_target, run_config};

    const TASKS: &str = r#"{
        // VS Code writes comments
        "version": "2.0.0",
        "tasks": [
            {
                "label": "build",
                "type": "shell",
                "command": "cargo",
                "args": ["build", "--package", "my app"],
                "options": { "cwd": "${workspaceFolder}/server", "env": { "RUST_LOG": "debug" }, "shell": {} },
                "problemMatcher": ["$rustc"],
            },
            { "label": "lint", "type": "npm", "script": "lint" },
            { "label": "all", "dependsOn": ["build", "lint"] },
            { "label": "open", "type": "process", "command": "${file}" },
            { "label": "build", "type": "shell", "command": "echo again" },
            { "label": "old", "type": "shell", "command": "make" },
        ],
    }"#;

    const LAUNCH: &str = r#"{
        "version": "0.2.0",
        "configurations": [
            {
                "name": "server",
                "type": "lldb",
                "request": "launch",
                "program": "${workspaceFolder}/target/debug/server",
                "args": ["--port", "8080"],
                "cwd": "${workspaceFolder}",
                "preLaunchTask": "build",
                "stopOnEntry": false
            },
            { "name": "py", "type": "python", "request": "launch", "program": "${file}", "console": "integratedTerminal" },
            { "name": "attach", "type": "lldb", "request": "attach", "pid": 4 },
            { "name": "mod", "type": "debugpy", "request": "launch", "module": "app" },
            { "name": "lint first", "type": "lldb", "request": "launch", "program": "a", "preLaunchTask": "lint" }
        ],
        "compounds": []
    }"#;

    fn sample() -> Preview {
        preview(
            Some(TASKS),
            Some(LAUNCH),
            &["old".to_string()],
            &[],
            &["lldb".to_string()],
        )
    }

    #[test]
    fn tasks_come_across_with_their_issues() {
        let p = sample();
        let names: Vec<&str> = p.configs.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["build", "all", "open"]);
        let build = &p.configs[0];
        assert_eq!(
            build.command.as_deref(),
            Some("cargo build --package 'my app'")
        );
        assert_eq!(build.cwd.as_deref(), Some("server"));
        assert_eq!(build.env.get("RUST_LOG").map(String::as_str), Some("debug"));
        // `all` has no command: its surviving dependencies run together.
        assert_eq!(p.configs[1].compound, ["build"]);
        assert!(p.configs[1].command.is_none());
        for issue in [
            Issue::UnsupportedField {
                item: "build".into(),
                field: "problemMatcher".into(),
            },
            Issue::UnsupportedField {
                item: "build".into(),
                field: "options.shell".into(),
            },
            Issue::ExtensionTaskType {
                item: "lint".into(),
                kind: "npm".into(),
            },
            Issue::DroppedDependency {
                item: "all".into(),
                name: "lint".into(),
            },
            Issue::UnresolvedVariable {
                item: "open".into(),
                variable: "${file}".into(),
            },
            Issue::Exists {
                item: "build".into(),
            },
            Issue::Exists { item: "old".into() },
        ] {
            assert!(p.issues.contains(&issue), "{issue:?} in {:#?}", p.issues);
        }
    }

    #[test]
    fn launch_configurations_become_debug_targets() {
        let p = sample();
        let names: Vec<&str> = p.targets.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["server", "py", "lint first"]);
        let server = &p.targets[0];
        assert_eq!(server.adapter, "lldb");
        assert_eq!(server.program, "target/debug/server");
        assert_eq!(server.cwd.as_deref(), Some("."));
        assert_eq!(server.args, ["--port", "8080"]);
        assert_eq!(server.before, ["build"]);
        assert_eq!(p.targets[1].adapter, "debugpy");
        assert_eq!(p.targets[2].before, Vec::<String>::new());
        for issue in [
            Issue::UnsupportedField {
                item: "server".into(),
                field: "stopOnEntry".into(),
            },
            Issue::UnresolvedVariable {
                item: "py".into(),
                variable: "${file}".into(),
            },
            Issue::UnknownAdapter {
                item: "py".into(),
                adapter: "debugpy".into(),
            },
            Issue::UnsupportedRequest {
                item: "attach".into(),
                request: "attach".into(),
            },
            Issue::Missing {
                item: "mod".into(),
                field: "program".into(),
            },
            Issue::UnsupportedField {
                item: "mod".into(),
                field: "module".into(),
            },
            Issue::DroppedDependency {
                item: "lint first".into(),
                name: "lint".into(),
            },
            Issue::UnsupportedField {
                item: ".vscode/launch.json".into(),
                field: "compounds".into(),
            },
        ] {
            assert!(p.issues.contains(&issue), "{issue:?} in {:#?}", p.issues);
        }
    }

    #[test]
    fn rendered_toml_reads_back_as_the_same_entries() {
        let p = sample();
        let text = render(&p);
        assert_eq!(run_config::parse(&text).unwrap(), p.configs);
        assert_eq!(debug_target::parse(&text).unwrap(), p.targets);
        assert!(
            text.contains("command = \"cargo build --package 'my app'\""),
            "{text}"
        );
    }

    #[test]
    fn broken_or_absent_files_are_reported_not_fatal() {
        let p = preview(Some("{ nope"), Some("[1]"), &[], &[], &[]);
        assert!(p.is_empty());
        assert!(matches!(
            p.issues.as_slice(),
            [
                Issue::Parse {
                    source: Source::Tasks,
                    ..
                },
                Issue::Parse {
                    source: Source::Launch,
                    ..
                }
            ]
        ));
        assert_eq!(preview(None, None, &[], &[], &[]), Preview::default());
        assert_eq!(Source::Tasks.path(), ".vscode/tasks.json");
    }

    #[test]
    fn a_task_with_neither_command_nor_dependencies_is_skipped() {
        let p = preview(
            Some(
                r#"{"tasks":[{"type":"shell"},{"label":"x","type":"shell"},{"label":"y","dependsOn":"z"}]}"#,
            ),
            None,
            &[],
            &[],
            &[],
        );
        assert_eq!(p.configs, []);
        assert!(p.issues.contains(&Issue::Missing {
            item: String::new(),
            field: "label".into()
        }));
        assert!(p.issues.contains(&Issue::Missing {
            item: "x".into(),
            field: "command".into()
        }));
        assert!(p.issues.contains(&Issue::Missing {
            item: "y".into(),
            field: "command".into()
        }));
    }

    #[test]
    fn jsonc_comments_and_trailing_commas_are_dropped() {
        assert_eq!(
            strip_jsonc("{\"a\": [1, /* x */ 2,], // c\n \"u\": \"http://x,]\",}")
                .replace(char::is_whitespace, ""),
            "{\"a\":[1,2],\"u\":\"http://x,]\"}"
        );
        assert_eq!(strip_jsonc(r#"{"a":"x\"//,}"}"#), r#"{"a":"x\"//,}"}"#);
    }

    #[test]
    fn plain_words_stay_bare_and_others_are_quoted() {
        assert_eq!(shell_word("--port=8080"), "--port=8080");
        assert_eq!(shell_word("a b"), "'a b'");
        assert_eq!(shell_word(""), "''");
        let mut issues = Vec::new();
        assert_eq!(resolve_path("${workspaceFolder}", "i", &mut issues), ".");
        assert_eq!(resolve_path("${workspaceRoot}/x", "i", &mut issues), "x");
        assert_eq!(
            resolve("${env:HOME}/${x", "i", &mut issues),
            "${env:HOME}/${x"
        );
        assert_eq!(
            issues,
            [Issue::UnresolvedVariable {
                item: "i".into(),
                variable: "${env:HOME}".into()
            }]
        );
    }
}

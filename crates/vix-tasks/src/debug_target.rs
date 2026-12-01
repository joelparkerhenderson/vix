//! Named debug targets (T821): what to debug, with which adapter, after
//! which prerequisite, kept beside the run configurations in
//! `.vix/run.toml`:
//!
//! ```toml
//! [[debug]]
//! name = "server"
//! adapter = "lldb"                 # a debug_adapters entry's adapter_id
//! before = ["build"]               # run configurations or tasks
//! program = "target/debug/server"  # relative to the project root
//! args = ["--port", "8080"]
//! cwd = "services/api"
//! env = { RUST_LOG = "debug" }
//! ```
//!
//! Pure apart from [`load`](crate::debug_target::load): [`parse`](crate::debug_target::parse) validates, [`prerequisite`](crate::debug_target::prerequisite) plans
//! the `before` steps with the run-configuration planner, and
//! [`DebugTarget::launch_arguments`](crate::debug_target::DebugTarget::launch_arguments) builds the DAP `launch` arguments the
//! host merges in. [`cargo_executable`](crate::debug_target::cargo_executable) reads the artifact a cargo build
//! printed, for the rust-analyzer Debug lens.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{Map, Value};

use crate::Task;
use crate::run_config::{self, Plan, RunConfig, RunConfigError};

/// One named debug target as written in `.vix/run.toml`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct DebugTarget {
    /// Display name, unique among the targets.
    pub name: String,
    /// The `adapter_id` of the `debug_adapters` entry that debugs it.
    pub adapter: String,
    /// The program to launch, relative to the project root (or absolute).
    pub program: String,
    /// Arguments passed to the program.
    #[serde(default)]
    pub args: Vec<String>,
    /// Working directory, relative to the project root; the root if unset.
    #[serde(default)]
    pub cwd: Option<String>,
    /// Environment variables set for the program.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// Run configurations or `tasks.toml` tasks that must succeed first.
    #[serde(default)]
    pub before: Vec<String>,
}

/// The `[[debug]]` half of the `run.toml` schema.
#[derive(Debug, Default, Deserialize)]
struct DebugFile {
    #[serde(default)]
    debug: Vec<DebugTarget>,
}

/// Parse the `[[debug]]` tables of a `run.toml` body (its `[[config]]`
/// tables are ignored), validating names and required fields.
///
/// # Errors
/// [`RunConfigError::Parse`], [`RunConfigError::Duplicate`] or
/// [`RunConfigError::Invalid`] (no name, adapter or program).
pub fn parse(text: &str) -> Result<Vec<DebugTarget>, RunConfigError> {
    let file: DebugFile = toml::from_str(text).map_err(|e| RunConfigError::Parse(e.to_string()))?;
    let mut seen = BTreeSet::new();
    for t in &file.debug {
        if t.name.trim().is_empty() {
            return Err(RunConfigError::Invalid(String::new()));
        }
        if !seen.insert(t.name.clone()) {
            return Err(RunConfigError::Duplicate(t.name.clone()));
        }
        if t.adapter.trim().is_empty() || t.program.trim().is_empty() {
            return Err(RunConfigError::Invalid(t.name.clone()));
        }
    }
    Ok(file.debug)
}

/// Load the targets of `<root>/.vix/run.toml`. A missing file is none.
///
/// # Errors
/// As [`parse`].
pub fn load(root: &Path) -> Result<Vec<DebugTarget>, RunConfigError> {
    match vix_authority::current().read_to_string(&root.join(".vix").join("run.toml")) {
        Ok(text) => parse(&text),
        Err(_) => Ok(Vec::new()),
    }
}

/// The plan of `target`'s `before` steps (empty when it has none).
///
/// # Errors
/// [`RunConfigError::Unknown`] or [`RunConfigError::Cycle`], as
/// [`run_config::plan_before`].
pub fn prerequisite(
    configs: &[RunConfig],
    tasks: &[Task],
    target: &DebugTarget,
) -> Result<Plan, RunConfigError> {
    run_config::plan_before(configs, tasks, &target.name, &target.before)
}

impl DebugTarget {
    /// The program, resolved against the project `root`.
    #[must_use]
    pub fn program_path(&self, root: &Path) -> PathBuf {
        root.join(&self.program)
    }

    /// The working directory, resolved against `root`; `root` when unset.
    #[must_use]
    pub fn cwd_path(&self, root: &Path) -> PathBuf {
        self.cwd
            .as_deref()
            .filter(|c| !c.trim().is_empty())
            .map_or_else(|| root.to_path_buf(), |c| root.join(c))
    }

    /// The `launch` arguments merged in after the adapter's own: `args` (an
    /// array), `cwd` and, when set, `env` (an object). `program` is set by
    /// the debugger itself from [`DebugTarget::program_path`].
    #[must_use]
    pub fn launch_arguments(&self, root: &Path) -> Map<String, Value> {
        let mut m = Map::new();
        m.insert(
            "args".to_string(),
            Value::Array(self.args.iter().cloned().map(Value::String).collect()),
        );
        m.insert(
            "cwd".to_string(),
            Value::String(self.cwd_path(root).to_string_lossy().into_owned()),
        );
        if !self.env.is_empty() {
            m.insert(
                "env".to_string(),
                Value::Object(
                    self.env
                        .iter()
                        .map(|(k, v)| (k.clone(), Value::String(v.clone())))
                        .collect(),
                ),
            );
        }
        m
    }
}

/// The executable a `cargo … --message-format=json` build produced: the last
/// `compiler-artifact` line whose `executable` is set, or `None` (lines
/// that are not JSON, such as `cargo`'s own progress, are skipped).
#[must_use]
pub fn cargo_executable<S: AsRef<str>>(lines: &[S]) -> Option<String> {
    lines
        .iter()
        .filter_map(|l| serde_json::from_str::<Value>(l.as_ref().trim()).ok())
        .filter(|v| v.get("reason").and_then(Value::as_str) == Some("compiler-artifact"))
        .filter_map(|v| {
            v.get("executable")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .next_back()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
        [[config]]
        name = "build"
        command = "cargo build"

        [[debug]]
        name = "server"
        adapter = "lldb"
        before = ["build"]
        program = "target/debug/server"
        args = ["--port", "8080"]
        cwd = "services/api"
        env = { RUST_LOG = "debug" }

        [[debug]]
        name = "script"
        adapter = "debugpy"
        program = "/abs/main.py"
    "#;

    #[test]
    fn parses_targets_and_ignores_configs() {
        let t = parse(SAMPLE).unwrap();
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].args, ["--port", "8080"]);
        assert_eq!(t[1].before, Vec::<String>::new());
        // And the run configurations ignore the targets.
        assert_eq!(run_config::parse(SAMPLE).unwrap().len(), 1);
        assert_eq!(parse("").unwrap(), []);
    }

    #[test]
    fn rejects_missing_fields_and_duplicates() {
        assert_eq!(
            parse("[[debug]]\nname='a'\nadapter='x'\nprogram=''\n").unwrap_err(),
            RunConfigError::Invalid("a".into())
        );
        assert_eq!(
            parse("[[debug]]\nname='a'\nadapter=' '\nprogram='p'\n").unwrap_err(),
            RunConfigError::Invalid("a".into())
        );
        assert_eq!(
            parse("[[debug]]\nname=''\nadapter='x'\nprogram='p'\n").unwrap_err(),
            RunConfigError::Invalid(String::new())
        );
        assert_eq!(
            parse(
                "[[debug]]\nname='a'\nadapter='x'\nprogram='p'\n\
                 [[debug]]\nname='a'\nadapter='x'\nprogram='q'\n"
            )
            .unwrap_err(),
            RunConfigError::Duplicate("a".into())
        );
        assert!(matches!(
            parse("[[debug]]\nname=1"),
            Err(RunConfigError::Parse(_))
        ));
    }

    #[test]
    fn prerequisite_plans_before_and_reports_unknown_names() {
        let configs = run_config::parse(SAMPLE).unwrap();
        let targets = parse(SAMPLE).unwrap();
        let p = prerequisite(&configs, &[], &targets[0]).unwrap();
        assert_eq!(p.shell_command(run_config::Shell::Posix), "cargo build");
        assert_eq!(
            prerequisite(&configs, &[], &targets[1]).unwrap(),
            Plan::default()
        );
        let mut bad = targets[1].clone();
        bad.before = vec!["nope".into()];
        assert_eq!(
            prerequisite(&configs, &[], &bad).unwrap_err(),
            RunConfigError::Unknown {
                config: "script".into(),
                name: "nope".into()
            }
        );
    }

    #[test]
    fn paths_and_launch_arguments_resolve_against_the_root() {
        let t = parse(SAMPLE).unwrap();
        let root = Path::new("/w");
        assert_eq!(t[0].program_path(root), Path::new("/w/target/debug/server"));
        assert_eq!(t[1].program_path(root), Path::new("/abs/main.py"));
        assert_eq!(t[0].cwd_path(root), Path::new("/w/services/api"));
        assert_eq!(t[1].cwd_path(root), Path::new("/w"));
        let a = t[0].launch_arguments(root);
        assert_eq!(a["args"], serde_json::json!(["--port", "8080"]));
        assert_eq!(
            a["cwd"],
            Value::String(Path::new("/w/services/api").to_string_lossy().into_owned())
        );
        assert_eq!(a["env"], serde_json::json!({"RUST_LOG": "debug"}));
        assert!(!t[1].launch_arguments(root).contains_key("env"));
    }

    #[test]
    fn cargo_executable_is_the_last_artifact_with_one() {
        let lines = [
            r#"{"reason":"compiler-artifact","executable":null,"target":{"name":"dep"}}"#,
            r#"{"reason":"compiler-artifact","executable":"/t/debug/deps/demo-1a2b"}"#,
            "   Compiling demo v0.1.0",
            r#"{"reason":"compiler-artifact","executable":null}"#,
            r#"{"reason":"build-finished","success":true}"#,
        ];
        assert_eq!(
            cargo_executable(&lines).as_deref(),
            Some("/t/debug/deps/demo-1a2b")
        );
        assert_eq!(cargo_executable::<&str>(&[]), None);
        assert_eq!(cargo_executable(&["not json"]), None);
    }

    #[test]
    fn load_of_a_missing_file_is_empty() {
        assert_eq!(load(Path::new("/nonexistent/project")).unwrap(), []);
    }
}

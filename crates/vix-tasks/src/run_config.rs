//! Named run configurations (T724): saved, shareable, compound, with
//! before-launch steps.
//!
//! A project keeps its configurations in `.vix/run.toml` (committed, so a team
//! shares them):
//!
//! ```toml
//! [[config]]
//! name = "api"
//! command = "cargo run -p api"
//! cwd = "services/api"          # optional, relative to the project root
//! env = { PORT = "8080" }       # optional
//! before = ["build"]            # run (and succeed) first; a config or a task
//!
//! [[config]]
//! name = "stack"
//! compound = ["api", "web"]     # run together
//! ```
//!
//! This module is pure: [`parse`](run_config::parse) reads the file, [`plan`](run_config::plan) flattens a
//! configuration into ordered [`Plan`](run_config::Plan) stages (before-launch steps first;
//! the members of a compound together), and [`Plan::shell_command`](run_config::Plan::shell_command) renders
//! one shell line for the host's single-command pipeline.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;

use serde::Deserialize;

use crate::Task;

/// One named run configuration as written in `.vix/run.toml`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct RunConfig {
    /// Display name, also how `before` and `compound` refer to it.
    pub name: String,
    /// The shell command to run (exclusive with `compound`).
    #[serde(default)]
    pub command: Option<String>,
    /// Working directory, relative to the project root.
    #[serde(default)]
    pub cwd: Option<String>,
    /// Environment variables set for the command.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// Configurations (or `tasks.toml` tasks) that must run first.
    #[serde(default)]
    pub before: Vec<String>,
    /// Configurations to run together (exclusive with `command`).
    #[serde(default)]
    pub compound: Vec<String>,
}

/// The `run.toml` schema.
#[derive(Debug, Default, Deserialize)]
struct RunFile {
    #[serde(default)]
    config: Vec<RunConfig>,
}

/// Why a run configuration could not be read or planned.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum RunConfigError {
    /// The file is not valid TOML for the schema (carries the parser message).
    Parse(String),
    /// Two configurations share a name.
    Duplicate(String),
    /// A configuration has neither or both of `command` and `compound`.
    Invalid(String),
    /// A `before` or `compound` entry names nothing known.
    Unknown {
        /// The configuration that refers to it.
        config: String,
        /// The missing name.
        name: String,
    },
    /// Configurations depend on each other in a loop.
    Cycle(String),
    /// The requested configuration does not exist.
    NotFound(String),
}

impl fmt::Display for RunConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse(m) => write!(f, "{m}"),
            Self::Duplicate(n) | Self::Invalid(n) | Self::Cycle(n) | Self::NotFound(n) => {
                write!(f, "{n}")
            }
            Self::Unknown { config, name } => write!(f, "{config}: {name}"),
        }
    }
}

impl std::error::Error for RunConfigError {}

/// Parse a `run.toml` body, validating names and shapes.
///
/// # Errors
/// [`RunConfigError::Parse`], [`RunConfigError::Duplicate`] or
/// [`RunConfigError::Invalid`].
pub fn parse(text: &str) -> Result<Vec<RunConfig>, RunConfigError> {
    let file: RunFile = toml::from_str(text).map_err(|e| RunConfigError::Parse(e.to_string()))?;
    let mut seen = BTreeSet::new();
    for c in &file.config {
        if c.name.trim().is_empty() {
            return Err(RunConfigError::Invalid(String::new()));
        }
        if !seen.insert(c.name.clone()) {
            return Err(RunConfigError::Duplicate(c.name.clone()));
        }
        let has_cmd = c.command.as_deref().is_some_and(|s| !s.trim().is_empty());
        if has_cmd != c.compound.is_empty() {
            return Err(RunConfigError::Invalid(c.name.clone()));
        }
    }
    Ok(file.config)
}

/// Load `<root>/.vix/run.toml`. A missing file is an empty list.
///
/// # Errors
/// As [`parse`].
pub fn load(root: &Path) -> Result<Vec<RunConfig>, RunConfigError> {
    match vix_authority::current().read_to_string(&root.join(".vix").join("run.toml")) {
        Ok(text) => parse(&text),
        Err(_) => Ok(Vec::new()),
    }
}

/// One command to run, with where and how.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    /// The configuration or task it came from.
    pub name: String,
    /// The shell command.
    pub command: String,
    /// Working directory relative to the project root.
    pub cwd: Option<String>,
    /// Environment variables.
    pub env: BTreeMap<String, String>,
}

/// Ordered stages; the steps of one stage run together, a stage starts only
/// when the previous one succeeded.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    /// The stages in order.
    pub stages: Vec<Vec<Step>>,
}

/// Flatten configuration `name` into a [`Plan`]. A `before` entry that is not
/// a configuration is looked up among `tasks` (the `tasks.toml` list).
///
/// # Errors
/// [`RunConfigError::NotFound`], [`RunConfigError::Unknown`] or
/// [`RunConfigError::Cycle`].
pub fn plan(configs: &[RunConfig], tasks: &[Task], name: &str) -> Result<Plan, RunConfigError> {
    let mut plan = Plan::default();
    let mut done = BTreeSet::new();
    let mut stack = Vec::new();
    expand(configs, tasks, name, None, &mut plan, &mut done, &mut stack)?;
    Ok(plan)
}

/// Plan the `names` that `referrer` must run first (a debug target's
/// `before`, T821), in order, as [`plan`] plans a configuration's `before`:
/// each is a configuration or a `tasks.toml` task, a shared dependency runs
/// once. No names is an empty plan.
///
/// # Errors
/// [`RunConfigError::Unknown`] (naming `referrer`) or
/// [`RunConfigError::Cycle`].
pub fn plan_before(
    configs: &[RunConfig],
    tasks: &[Task],
    referrer: &str,
    names: &[String],
) -> Result<Plan, RunConfigError> {
    let mut plan = Plan::default();
    let mut done = BTreeSet::new();
    let mut stack = Vec::new();
    for name in names {
        expand(
            configs,
            tasks,
            name,
            Some(referrer),
            &mut plan,
            &mut done,
            &mut stack,
        )?;
    }
    Ok(plan)
}

/// Depth-first expansion of `name` and its `before` dependencies into `plan`
/// stages, dependencies first. `done` memoizes finished names (diamond
/// dependencies run once); `stack` is the current path, so revisiting a name on
/// it is a [`RunConfigError::Cycle`]. `referrer` is the config that named
/// `name` (None for the root), used for error messages and to allow a plain
/// discovered task as a `before` entry.
fn expand(
    configs: &[RunConfig],
    tasks: &[Task],
    name: &str,
    referrer: Option<&str>,
    plan: &mut Plan,
    done: &mut BTreeSet<String>,
    stack: &mut Vec<String>,
) -> Result<(), RunConfigError> {
    if done.contains(name) {
        return Ok(());
    }
    if stack.iter().any(|s| s == name) {
        return Err(RunConfigError::Cycle(name.to_string()));
    }
    let Some(cfg) = configs.iter().find(|c| c.name == name) else {
        // A before entry may be a plain task.
        if let (Some(_), Some(task)) = (referrer, tasks.iter().find(|t| t.name == name)) {
            done.insert(name.to_string());
            plan.stages.push(vec![Step {
                name: task.name.clone(),
                command: task.command.clone(),
                cwd: None,
                env: BTreeMap::new(),
            }]);
            return Ok(());
        }
        return Err(match referrer {
            Some(r) => RunConfigError::Unknown {
                config: r.to_string(),
                name: name.to_string(),
            },
            None => RunConfigError::NotFound(name.to_string()),
        });
    };
    stack.push(name.to_string());
    for b in &cfg.before {
        expand(configs, tasks, b, Some(name), plan, done, stack)?;
    }
    let mut stage = Vec::new();
    if cfg.compound.is_empty() {
        stage.push(step_of(cfg));
    } else {
        for m in &cfg.compound {
            let Some(member) = configs.iter().find(|c| &c.name == m) else {
                return Err(RunConfigError::Unknown {
                    config: name.to_string(),
                    name: m.clone(),
                });
            };
            if stack.iter().any(|s| s == m) {
                return Err(RunConfigError::Cycle(m.clone()));
            }
            for b in &member.before {
                expand(configs, tasks, b, Some(m), plan, done, stack)?;
            }
            if member.compound.is_empty() {
                stage.push(step_of(member));
            } else {
                // A nested compound runs as its own earlier-or-same group:
                // flatten its members into this stage.
                for mm in &member.compound {
                    if let Some(leaf) = configs.iter().find(|c| &c.name == mm)
                        && leaf.compound.is_empty()
                    {
                        stage.push(step_of(leaf));
                    }
                }
            }
        }
    }
    stack.pop();
    done.insert(name.to_string());
    plan.stages.push(stage);
    Ok(())
}

/// The runnable [`Step`] for one configuration; a config without a `command`
/// (a pure grouping of `before` entries) becomes an empty command.
fn step_of(c: &RunConfig) -> Step {
    // No command is the empty command.
    let mut command = String::new();
    if let Some(given) = &c.command {
        command.clone_from(given);
    }
    Step {
        name: c.name.clone(),
        command,
        cwd: c.cwd.clone(),
        env: c.env.clone(),
    }
}

/// Which shell dialect to render for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shell {
    /// `sh`-compatible (Linux, macOS, BSD).
    Posix,
    /// Windows `cmd.exe`.
    Cmd,
}

/// Quote `s` as one POSIX shell word.
pub(crate) fn posix_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// `name` reduced to characters `cmd.exe` prints literally in an `echo`
/// inside a parenthesized block: anything else (`^ & | < > ( ) % ! "` and
/// the like) becomes `_`.
fn cmd_echo_safe(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_alphanumeric() || " -_.:/\\@+=,#~".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect()
}

impl Step {
    /// This step as one shell command (cwd and env applied). A `cwd` is
    /// scoped to the step, so the steps and stages after it still run in
    /// the project root: a POSIX subshell, `pushd`/`popd` on `cmd.exe`.
    #[must_use]
    pub fn shell_command(&self, shell: Shell) -> String {
        use std::fmt::Write as _;
        match shell {
            Shell::Posix => {
                let mut s = String::new();
                if !self.env.is_empty() {
                    s.push_str("env ");
                    for (k, v) in &self.env {
                        let _ = write!(s, "{k}={} ", posix_quote(v));
                    }
                }
                s.push_str(&self.command);
                match &self.cwd {
                    Some(cwd) => format!("( cd {} && {s} )", posix_quote(cwd)),
                    None => s,
                }
            }
            Shell::Cmd => {
                let mut s = String::new();
                if let Some(cwd) = &self.cwd {
                    let _ = write!(s, "pushd \"{cwd}\" && ");
                }
                for (k, v) in &self.env {
                    let _ = write!(s, "set \"{k}={v}\" && ");
                }
                s.push_str(&self.command);
                if self.cwd.is_some() {
                    s.push_str(" && popd");
                }
                s
            }
        }
    }
}

impl Plan {
    /// The whole plan as one shell line: stages joined with `&&`, so a stage
    /// starts only when the one before it succeeded.
    ///
    /// The steps of a stage run together on POSIX shells: each is a
    /// background job whose pid is kept, every one is waited for with
    /// `wait <pid>` (a bare `wait` would discard their statuses), and a
    /// step that failed is named on stderr as `vix: <name> failed (<status>):
    /// <command>`; the stage fails when any step did. `cmd.exe` has no job
    /// control, so there they run in order: a failed step prints `vix: <name>
    /// failed` on stderr and ends the line with exit status 1, so neither the
    /// rest of its stage nor the next stage runs (T817).
    #[must_use]
    pub fn shell_command(&self, shell: Shell) -> String {
        let several = self.stages.iter().filter(|s| !s.is_empty()).count() > 1;
        let stages: Vec<String> = self
            .stages
            .iter()
            .filter(|s| !s.is_empty())
            .map(|stage| {
                let cmds: Vec<String> = stage.iter().map(|s| s.shell_command(shell)).collect();
                match (shell, cmds.len()) {
                    // A command holding `||` or `&` of its own must not take
                    // the next stage with it.
                    (Shell::Cmd, 1) if several => format!("({})", cmds.concat()),
                    (_, 1) => cmds.concat(),
                    (Shell::Posix, _) => {
                        // Each child's pid is kept so `wait <pid>` yields its own
                        // exit status; a bare `wait` would discard every failure.
                        let jobs: Vec<String> = cmds
                            .iter()
                            .enumerate()
                            .map(|(i, c)| format!("( {c} ) & p{i}=$!;"))
                            .collect();
                        let waits: Vec<String> = stage
                            .iter()
                            .zip(&cmds)
                            .enumerate()
                            .map(|(i, (step, c))| {
                                format!(
                                    "wait $p{i} || {{ s=$?; echo \"vix: \"{}\" failed ($s): \"{} >&2; }};",
                                    posix_quote(&step.name),
                                    posix_quote(c)
                                )
                            })
                            .collect();
                        format!(
                            "{{ s=0; {} {} [ \"$s\" -eq 0 ]; }}",
                            jobs.join(" "),
                            waits.join(" ")
                        )
                    }
                    // The outer pair matters: `cmd.exe` binds `&&` tighter than
                    // `||`, so `a || x && b` would skip `b` when `a` succeeds (T979).
                    (Shell::Cmd, _) => stage
                        .iter()
                        .zip(&cmds)
                        .map(|(step, c)| {
                            format!(
                                "(({c}) || (echo vix: {} failed 1>&2 & exit 1))",
                                cmd_echo_safe(&step.name)
                            )
                        })
                        .collect::<Vec<_>>()
                        .join(" && "),
                }
            })
            .collect();
        stages.join(" && ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
        [[config]]
        name = "build"
        command = "cargo build"

        [[config]]
        name = "api"
        command = "cargo run -p api"
        cwd = "services/api"
        env = { PORT = "8080" }
        before = ["build"]

        [[config]]
        name = "web"
        command = "npm run dev"

        [[config]]
        name = "stack"
        compound = ["api", "web"]
    "#;

    #[test]
    fn parses_and_validates() {
        let c = parse(SAMPLE).unwrap();
        assert_eq!(c.len(), 4);
        assert_eq!(c[1].env.get("PORT").map(String::as_str), Some("8080"));
        assert_eq!(
            parse("[[config]]\nname='a'\n").unwrap_err(),
            RunConfigError::Invalid("a".into())
        );
        assert_eq!(
            parse("[[config]]\nname='a'\ncommand='x'\n[[config]]\nname='a'\ncommand='y'\n")
                .unwrap_err(),
            RunConfigError::Duplicate("a".into())
        );
        assert_eq!(
            parse("[[config]]\nname='a'\ncommand='x'\ncompound=['b']\n").unwrap_err(),
            RunConfigError::Invalid("a".into())
        );
        assert!(matches!(parse("= nope"), Err(RunConfigError::Parse(_))));
        assert_eq!(parse("").unwrap(), []);
    }

    #[test]
    fn plan_puts_before_steps_first() {
        let c = parse(SAMPLE).unwrap();
        let p = plan(&c, &[], "api").unwrap();
        assert_eq!(p.stages.len(), 2);
        assert_eq!(p.stages[0][0].name, "build");
        assert_eq!(p.stages[1][0].name, "api");
        assert_eq!(
            p.shell_command(Shell::Posix),
            "cargo build && ( cd 'services/api' && env PORT='8080' cargo run -p api )"
        );
    }

    #[test]
    fn compound_runs_members_together() {
        let c = parse(SAMPLE).unwrap();
        let p = plan(&c, &[], "stack").unwrap();
        // build (api's before), then api + web together.
        assert_eq!(p.stages.len(), 2);
        assert_eq!(p.stages[1].len(), 2);
        let sh = p.shell_command(Shell::Posix);
        assert!(sh.starts_with("cargo build && { s=0; ( ( cd 'services/api'"));
        assert!(
            sh.contains("echo \"vix: \"'api'\" failed ($s): \"'( cd"),
            "{sh}"
        );
        assert!(sh.ends_with("[ \"$s\" -eq 0 ]; }"));
        let cmd = p.shell_command(Shell::Cmd);
        assert!(cmd.starts_with("(cargo build) && ((pushd \"services/api\" && set \"PORT=8080\" && cargo run -p api && popd) || (echo vix: api failed 1>&2 & exit 1)) && ((npm run dev) || (echo vix: web failed 1>&2 & exit 1))"), "{cmd}");
    }

    #[test]
    fn before_may_name_a_task_and_shared_befores_run_once() {
        let c = parse(
            "[[config]]\nname='a'\ncommand='A'\nbefore=['lint']\n\
             [[config]]\nname='b'\ncommand='B'\nbefore=['lint']\n\
             [[config]]\nname='ab'\ncompound=['a','b']\n",
        )
        .unwrap();
        let tasks = [Task {
            name: "lint".into(),
            command: "make lint".into(),
            matcher: None,
        }];
        let p = plan(&c, &tasks, "ab").unwrap();
        assert_eq!(
            p.shell_command(Shell::Cmd),
            "(make lint) && ((A) || (echo vix: a failed 1>&2 & exit 1)) && ((B) || (echo vix: b failed 1>&2 & exit 1))"
        );
    }

    #[test]
    fn reports_unknown_cycle_and_missing() {
        let c = parse("[[config]]\nname='a'\ncommand='A'\nbefore=['zzz']\n").unwrap();
        assert_eq!(
            plan(&c, &[], "a").unwrap_err(),
            RunConfigError::Unknown {
                config: "a".into(),
                name: "zzz".into()
            }
        );
        assert_eq!(
            plan(&c, &[], "nope").unwrap_err(),
            RunConfigError::NotFound("nope".into())
        );
        let c = parse(
            "[[config]]\nname='a'\ncommand='A'\nbefore=['b']\n\
             [[config]]\nname='b'\ncommand='B'\nbefore=['a']\n",
        )
        .unwrap();
        assert!(matches!(plan(&c, &[], "a"), Err(RunConfigError::Cycle(_))));
    }

    #[test]
    fn single_quotes_in_values_are_escaped() {
        let s = Step {
            name: "x".into(),
            command: "run".into(),
            cwd: None,
            env: BTreeMap::from([("K".into(), "it's".into())]),
        };
        assert_eq!(s.shell_command(Shell::Posix), "env K='it'\\''s' run");
    }

    #[test]
    fn a_step_cwd_does_not_leak_into_later_steps() {
        let s = Step {
            name: "x".into(),
            command: "run".into(),
            cwd: Some("sub dir".into()),
            env: BTreeMap::new(),
        };
        assert_eq!(s.shell_command(Shell::Posix), "( cd 'sub dir' && run )");
        assert_eq!(
            s.shell_command(Shell::Cmd),
            "pushd \"sub dir\" && run && popd"
        );
    }

    #[test]
    fn cmd_echo_names_lose_metacharacters() {
        assert_eq!(
            cmd_echo_safe("web (dev) & <api>|50%!"),
            "web _dev_ _ _api__50__"
        );
        assert_eq!(cmd_echo_safe("api-v2.1"), "api-v2.1");
    }

    #[test]
    fn plan_before_plans_each_name_once_and_names_the_referrer() {
        let c = parse(SAMPLE).unwrap();
        let tasks = [Task {
            name: "lint".into(),
            command: "make lint".into(),
            matcher: None,
        }];
        let p = plan_before(
            &c,
            &tasks,
            "dbg",
            &["api".into(), "build".into(), "lint".into()],
        )
        .unwrap();
        let names: Vec<&str> = p.stages.iter().map(|s| s[0].name.as_str()).collect();
        assert_eq!(names, ["build", "api", "lint"]);
        assert_eq!(plan_before(&c, &[], "dbg", &[]).unwrap(), Plan::default());
        assert_eq!(
            plan_before(&c, &[], "dbg", &["zzz".into()]).unwrap_err(),
            RunConfigError::Unknown {
                config: "dbg".into(),
                name: "zzz".into()
            }
        );
    }

    #[test]
    fn load_of_a_missing_file_is_empty() {
        assert_eq!(load(Path::new("/nonexistent/project")).unwrap(), []);
    }
}

#[cfg(test)]
mod cov_tests {
    use super::*;

    fn cfg(name: &str, command: Option<&str>, before: &[&str], compound: &[&str]) -> RunConfig {
        RunConfig {
            name: name.into(),
            command: command.map(Into::into),
            before: before.iter().map(|s| (*s).into()).collect(),
            compound: compound.iter().map(|s| (*s).into()).collect(),
            ..RunConfig::default()
        }
    }

    #[test]
    fn errors_display_the_offending_names() {
        assert_eq!(
            RunConfigError::Parse("bad toml".into()).to_string(),
            "bad toml"
        );
        assert_eq!(RunConfigError::Duplicate("a".into()).to_string(), "a");
        assert_eq!(RunConfigError::Cycle("c".into()).to_string(), "c");
        assert_eq!(
            RunConfigError::Unknown {
                config: "stack".into(),
                name: "ghost".into()
            }
            .to_string(),
            "stack: ghost"
        );
    }

    #[test]
    fn blank_names_are_invalid() {
        let err = parse("[[config]]\nname = \"  \"\ncommand = \"x\"\n").unwrap_err();
        assert_eq!(err, RunConfigError::Invalid(String::new()));
        assert!(matches!(parse("[[config"), Err(RunConfigError::Parse(_))));
    }

    #[test]
    fn load_reads_dot_vix_run_toml_and_reports_parse_errors() {
        let dir = std::env::temp_dir().join(format!("vix-runcfg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".vix")).unwrap();
        std::fs::write(
            dir.join(".vix").join("run.toml"),
            "[[config]]\nname = \"go\"\ncommand = \"make\"\n",
        )
        .unwrap();
        assert_eq!(load(&dir).unwrap()[0].name, "go");
        std::fs::write(dir.join(".vix").join("run.toml"), "[[config").unwrap();
        assert!(matches!(load(&dir), Err(RunConfigError::Parse(_))));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn compounds_report_unknown_members_cycles_and_flatten_nested_groups() {
        let missing = [cfg("stack", None, &[], &["ghost"])];
        assert_eq!(
            plan(&missing, &[], "stack").unwrap_err(),
            RunConfigError::Unknown {
                config: "stack".into(),
                name: "ghost".into()
            }
        );
        // A compound that lists itself is a cycle.
        let looped = [cfg("a", None, &[], &["a"])];
        assert_eq!(
            plan(&looped, &[], "a").unwrap_err(),
            RunConfigError::Cycle("a".into())
        );
        // A nested compound is flattened into its parent's stage; members of
        // it that are themselves compounds are skipped.
        let nested = [
            cfg("x", Some("run x"), &[], &[]),
            cfg("y", Some("run y"), &[], &[]),
            cfg("inner", None, &[], &["x", "deep"]),
            cfg("deep", None, &[], &["y"]),
            cfg("outer", None, &[], &["inner", "y"]),
        ];
        let p = plan(&nested, &[], "outer").unwrap();
        assert_eq!(p.stages.len(), 1);
        let cmds: Vec<&str> = p.stages[0].iter().map(|s| s.command.as_str()).collect();
        assert_eq!(cmds, ["run x", "run y"]);
    }

    #[test]
    fn a_config_that_only_groups_before_entries_runs_an_empty_command() {
        // parse() rejects it, but a hand-built grouping still plans.
        let group = [
            cfg("setup", Some("echo setup"), &[], &[]),
            cfg("group", None, &["setup"], &[]),
        ];
        let p = plan(&group, &[], "group").unwrap();
        assert_eq!(p.stages.len(), 2);
        assert_eq!(p.stages[0][0].command, "echo setup");
        assert_eq!(p.stages[1][0].command, "");
    }
}

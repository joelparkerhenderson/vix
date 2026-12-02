//! Named debug targets and the VS Code import (T821,
//! `crates/vix-tasks/spec` "Debug targets", `crates/vix-dap/spec`).
//!
//! **Run → Debug Target…** starts a `[[debug]]` entry of `.vix/run.toml`
//! with the adapter it names, after its prerequisite succeeded, whatever file
//! is active; **Start or Continue** (`F5` in the VS Code keymaps) continues a
//! paused session or starts a target. The rust-analyzer **Debug** lens builds
//! its runnable and debugs the artifact the same way. **Project → Import VS
//! Code Tasks and Launch…** previews what `.vscode/tasks.json` and
//! `launch.json` would add before appending it to `run.toml`.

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

use std::path::Path;

use serde_json::{Map, Value};

use super::App;
use super::ide_parity::{ChoiceList, ChoicePurpose};
use crate::tasks::vscode_import::{self, Issue};
use crate::tasks::{debug_target, run_config};

/// What a pending debug launch runs once its prerequisite exits 0.
#[derive(Debug, Clone)]
pub(crate) enum PendingProgram {
    /// A program path known up front (a debug target).
    Known(String),
    /// The executable a cargo build prints (the rust-analyzer Debug lens):
    /// the last one seen so far.
    CargoArtifact(Option<String>),
}

/// A debug session waiting for its prerequisite command to succeed.
#[derive(Debug, Clone)]
pub(crate) struct PendingDebugLaunch {
    /// The target or lens title, for the status line.
    label: String,
    /// The adapter to start.
    adapter: crate::dap::DebugAdapter,
    /// What to launch.
    program: PendingProgram,
    /// `launch` arguments merged last (`args`, `cwd`, `env`).
    extra: Map<String, Value>,
}

/// The shell a plan is rendered for: a remote workspace's is POSIX even
/// from a Windows client (T716).
fn shell() -> run_config::Shell {
    if crate::authority::current().shell_is_posix() {
        run_config::Shell::Posix
    } else {
        run_config::Shell::Cmd
    }
}

impl App {
    /// **Run → Debug Target…**: pick a `[[debug]]` target and start it.
    pub(super) fn open_debug_targets(&mut self) {
        let targets = match debug_target::load(&self.root) {
            Ok(t) => t,
            Err(e) => {
                self.report_run_config_error(&e);
                return;
            }
        };
        if targets.is_empty() {
            self.status = t!("status.debug_target_none").to_string();
            return;
        }
        let rows = targets
            .iter()
            .map(|t| format!("{}  -  {}: {}", t.name, t.adapter, t.program))
            .collect();
        self.choice_list = Some(ChoiceList {
            panel: vix_choice_list::Panel::new(
                t!("ui.debug_target").to_string(),
                t!("ui.debug_target_hint").to_string(),
                rows,
            ),
            purpose: ChoicePurpose::DebugTarget {
                names: targets.into_iter().map(|t| t.name).collect(),
            },
        });
    }

    /// Start debug target `name`: run its prerequisite, if any, and launch
    /// its adapter when that succeeded (at once without one).
    pub(super) fn start_debug_target(&mut self, name: &str) {
        let loaded = run_config::load(&self.root)
            .and_then(|c| debug_target::load(&self.root).map(|t| (c, t)));
        let (configs, targets) = match loaded {
            Ok(both) => both,
            Err(e) => {
                self.report_run_config_error(&e);
                return;
            }
        };
        let Some(target) = targets.into_iter().find(|t| t.name == name) else {
            self.report_run_config_error(&run_config::RunConfigError::NotFound(name.to_string()));
            return;
        };
        let Some(adapter) = self
            .settings
            .debug_adapters
            .iter()
            .find(|a| a.adapter_id == target.adapter)
            .cloned()
        else {
            self.status =
                t!("status.debug_target_no_adapter", adapter = target.adapter).to_string();
            return;
        };
        let tasks = crate::tasks::load(&self.root);
        let plan = match debug_target::prerequisite(&configs, &tasks, &target) {
            Ok(p) => p,
            Err(e) => {
                self.report_run_config_error(&e);
                return;
            }
        };
        self.last_debug_target = Some(target.name.clone());
        let pending = PendingDebugLaunch {
            label: target.name.clone(),
            adapter,
            program: PendingProgram::Known(
                target
                    .program_path(&self.root)
                    .to_string_lossy()
                    .into_owned(),
            ),
            extra: target.launch_arguments(&self.root),
        };
        let root = self.root.clone();
        let command = plan.shell_command(shell());
        self.begin_debug_launch(pending, &root, &command);
    }

    /// **Start or Continue** (`F5` in the VS Code keymaps): continue a paused
    /// session; otherwise start the last target, the only one, or pick among
    /// several, falling back to **Run → Start** for the active file.
    pub(super) fn start_or_continue(&mut self) {
        if self.dap.is_stopped() {
            self.run_dap_action("run.continue");
            return;
        }
        if self.dap.is_active() {
            self.status = t!("status.debug_already_running").to_string();
            return;
        }
        let names: Vec<String> = debug_target::load(&self.root)
            .unwrap_or_default()
            .into_iter()
            .map(|t| t.name)
            .collect();
        if let Some(last) = self.last_debug_target.clone()
            && names.contains(&last)
        {
            self.start_debug_target(&last);
            return;
        }
        match names.as_slice() {
            [] => self.start_debugger(crate::dap::StartMode::Launch),
            [only] => {
                let only = only.clone();
                self.start_debug_target(&only);
            }
            _ => self.open_debug_targets(),
        }
    }

    /// The rust-analyzer **Debug** lens: build with `build` in `dir`, then
    /// debug the artifact it printed with the `rs` adapter.
    pub(super) fn debug_cargo_runnable(
        &mut self,
        title: &str,
        dir: &Path,
        build: &str,
        exe_args: Vec<String>,
    ) {
        let Some(adapter) = self.adapter_for(Path::new("main.rs")) else {
            self.status = t!("status.debug_no_adapter").to_string();
            return;
        };
        let mut extra = Map::new();
        extra.insert(
            "args".to_string(),
            Value::Array(exe_args.into_iter().map(Value::String).collect()),
        );
        extra.insert(
            "cwd".to_string(),
            Value::String(dir.to_string_lossy().into_owned()),
        );
        let pending = PendingDebugLaunch {
            label: title.to_string(),
            adapter,
            program: PendingProgram::CargoArtifact(None),
            extra,
        };
        self.begin_debug_launch(pending, dir, build);
    }

    /// Run `command` (the prerequisite) in `dir` and keep `pending` for
    /// when it finishes; an empty command launches at once.
    fn begin_debug_launch(&mut self, pending: PendingDebugLaunch, dir: &Path, command: &str) {
        if command.trim().is_empty() {
            if let PendingProgram::Known(program) = &pending.program {
                let program = program.clone();
                self.launch_debug(&pending.adapter, &program, pending.extra);
            }
            return;
        }
        if self.running_command.is_some() {
            self.status = t!("status.command_busy").to_string();
            return;
        }
        self.run_command_in(dir, command);
        if self.running_command.is_some() {
            self.status = t!("status.debug_target_building", name = pending.label).to_string();
            self.debug_launch_pending = Some(pending);
        }
    }

    /// Start `adapter` on `program` with every breakpoint.
    fn launch_debug(
        &mut self,
        adapter: &crate::dap::DebugAdapter,
        program: &str,
        extra: Map<String, Value>,
    ) {
        let bps = self.breakpoint_map();
        // A remote adapter starts in the workspace root (T716).
        let remote = !crate::authority::current().is_local();
        self.dap.set_workdir(remote.then(|| self.root.clone()));
        if self.dap.start_launch_with(adapter, program, bps, extra) {
            self.dap_view.clear();
            self.visible.set(crate::app::Visible::DEBUG_PANEL, true);
            self.status = t!("status.debug_started").to_string();
        } else {
            self.status = super::lsp_dap::debug_failed_status(adapter);
        }
    }

    /// Note the executable a cargo build line names, while a Debug lens
    /// waits for its build.
    pub(super) fn capture_debug_build_line(&mut self, line: &str) {
        if let Some(PendingDebugLaunch {
            program: PendingProgram::CargoArtifact(found),
            ..
        }) = self.debug_launch_pending.as_mut()
            && let Some(exe) = debug_target::cargo_executable(&[line])
        {
            *found = Some(exe);
        }
    }

    /// Called when a command finishes: launch the debug session waiting on
    /// it when it exited 0; otherwise say the adapter was not started.
    pub(super) fn debug_prerequisite_finished(&mut self, exit_code: i32) {
        let Some(pending) = self.debug_launch_pending.take() else {
            return;
        };
        if exit_code != 0 {
            let note = t!(
                "status.debug_target_prerequisite_failed",
                name = pending.label,
                code = exit_code
            )
            .to_string();
            self.messages.error(note.clone());
            self.status = note;
            return;
        }
        let program = match pending.program {
            PendingProgram::Known(p) | PendingProgram::CargoArtifact(Some(p)) => p,
            PendingProgram::CargoArtifact(None) => {
                self.status = t!("status.debug_lens_no_executable").to_string();
                return;
            }
        };
        self.launch_debug(&pending.adapter, &program, pending.extra);
    }

    /// Enter on a row of the target picker or the import preview.
    pub(super) fn activate_debug_target_choice(&mut self, purpose: ChoicePurpose, row: usize) {
        match purpose {
            ChoicePurpose::DebugTarget { names } => {
                if let Some(name) = names.get(row) {
                    self.start_debug_target(name);
                }
            }
            ChoicePurpose::VscodeImport {
                text,
                configs,
                targets,
            } => self.save_vscode_import(&text, configs, targets),
            _ => {}
        }
    }

    // ----- VS Code import -------------------------------------------------

    /// **Project → Import VS Code Tasks and Launch…**: preview what
    /// `.vscode/tasks.json` and `launch.json` would add to `run.toml`.
    pub(super) fn open_vscode_import(&mut self) {
        let auth = crate::authority::current();
        let dir = self.root.join(".vscode");
        let tasks = auth.read_to_string(&dir.join("tasks.json")).ok();
        let launch = auth.read_to_string(&dir.join("launch.json")).ok();
        if tasks.is_none() && launch.is_none() {
            self.status = t!("status.vscode_import_none").to_string();
            return;
        }
        let loaded = run_config::load(&self.root)
            .and_then(|c| debug_target::load(&self.root).map(|t| (c, t)));
        let (configs, targets) = match loaded {
            Ok(both) => both,
            Err(e) => {
                self.report_run_config_error(&e);
                return;
            }
        };
        let config_names: Vec<String> = configs.into_iter().map(|c| c.name).collect();
        let target_names: Vec<String> = targets.into_iter().map(|t| t.name).collect();
        let adapters: Vec<String> = self
            .settings
            .debug_adapters
            .iter()
            .map(|a| a.adapter_id.clone())
            .collect();
        let preview = vscode_import::preview(
            tasks.as_deref(),
            launch.as_deref(),
            &config_names,
            &target_names,
            &adapters,
        );
        let mut rows: Vec<String> = Vec::new();
        for c in &preview.configs {
            let command = c.command.clone().unwrap_or_else(|| c.compound.join(" + "));
            rows.push(t!("ui.vscode_import_config", name = c.name, command = command).to_string());
        }
        for t in &preview.targets {
            rows.push(
                t!(
                    "ui.vscode_import_debug",
                    name = t.name,
                    adapter = t.adapter,
                    program = t.program
                )
                .to_string(),
            );
        }
        rows.extend(preview.issues.iter().map(issue_row));
        let text = if preview.is_empty() {
            String::new()
        } else {
            vscode_import::render(&preview)
        };
        self.choice_list = Some(ChoiceList {
            panel: vix_choice_list::Panel::new(
                t!("ui.vscode_import").to_string(),
                t!("ui.vscode_import_hint").to_string(),
                rows,
            ),
            purpose: ChoicePurpose::VscodeImport {
                text,
                configs: preview.configs.len(),
                targets: preview.targets.len(),
            },
        });
    }

    /// Append the previewed import `text` to `.vix/run.toml`, unless the
    /// workspace's trust was declined or the result would not parse.
    pub(super) fn save_vscode_import(&mut self, text: &str, configs: usize, targets: usize) {
        if text.is_empty() {
            self.status = t!("status.vscode_import_empty").to_string();
            return;
        }
        if self.project_trust_declined() {
            let note = t!("msg.vscode_import_untrusted").to_string();
            self.messages.error(note.clone());
            self.status = note;
            return;
        }
        let auth = crate::authority::current();
        let dir = self.root.join(".vix");
        let path = dir.join("run.toml");
        let existing = auth.read_to_string(&path).unwrap_or_default();
        let combined = if existing.trim().is_empty() {
            text.to_string()
        } else if existing.ends_with('\n') {
            format!("{existing}\n{text}")
        } else {
            format!("{existing}\n\n{text}")
        };
        if let Err(e) = run_config::parse(&combined).and_then(|_| debug_target::parse(&combined)) {
            self.report_run_config_error(&e);
            return;
        }
        let written = auth
            .create_dir_all(&dir)
            .and_then(|()| auth.write(&path, combined.as_bytes()));
        if let Err(e) = written {
            self.messages
                .error(t!("msg.command_failed", error = e).to_string());
            return;
        }
        self.status = t!(
            "status.vscode_import_saved",
            configs = configs,
            targets = targets
        )
        .to_string();
    }
}

/// One preview row for an import issue.
fn issue_row(issue: &Issue) -> String {
    match issue {
        Issue::Parse { source, error } => {
            t!(
                "ui.vscode_import_parse",
                file = source.path(),
                error = error
            )
        }
        Issue::UnresolvedVariable { item, variable } => {
            t!(
                "ui.vscode_import_variable",
                item = item,
                variable = variable
            )
        }
        Issue::ExtensionTaskType { item, kind } => {
            t!("ui.vscode_import_extension", item = item, kind = kind)
        }
        Issue::UnsupportedField { item, field } => {
            t!("ui.vscode_import_field", item = item, field = field)
        }
        Issue::UnsupportedRequest { item, request } => {
            t!("ui.vscode_import_request", item = item, request = request)
        }
        Issue::Missing { item, field } => {
            t!("ui.vscode_import_missing", item = item, field = field)
        }
        Issue::Exists { item } => t!("ui.vscode_import_exists", item = item),
        Issue::UnknownAdapter { item, adapter } => {
            t!("ui.vscode_import_adapter", item = item, adapter = adapter)
        }
        Issue::DroppedDependency { item, name } => {
            t!("ui.vscode_import_dependency", item = item, name = name)
        }
    }
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_scratch::Scratch;

    fn pending(program: PendingProgram) -> PendingDebugLaunch {
        PendingDebugLaunch {
            label: "Debug".into(),
            adapter: crate::dap::DebugAdapter::new(
                "x",
                vec!["rs".into()],
                vec!["/nonexistent/vix-t821-adapter".into()],
            ),
            program,
            extra: Map::new(),
        }
    }

    #[test]
    fn the_build_output_names_the_program_and_its_exit_decides() {
        let s = Scratch::new("t821-artifact");
        let mut app = crate::app::cov4::app_at(s.path());
        app.debug_launch_pending = Some(pending(PendingProgram::CargoArtifact(None)));
        app.capture_debug_build_line("   Compiling demo v0.1.0");
        app.capture_debug_build_line(r#"{"reason":"compiler-artifact","executable":"/t/demo"}"#);
        app.capture_debug_build_line(r#"{"reason":"compiler-artifact","executable":null}"#);
        assert!(matches!(
            &app.debug_launch_pending,
            Some(PendingDebugLaunch {
                program: PendingProgram::CargoArtifact(Some(p)),
                ..
            }) if p == "/t/demo"
        ));
        // The adapter cannot spawn here: the launch is attempted and fails.
        app.debug_prerequisite_finished(0);
        assert!(app.debug_launch_pending.is_none());
        assert_eq!(
            app.status,
            t!(
                "status.debug_failed_command",
                command = "/nonexistent/vix-t821-adapter"
            )
            .to_string()
        );

        app.debug_launch_pending = Some(pending(PendingProgram::CargoArtifact(None)));
        app.debug_prerequisite_finished(0);
        assert_eq!(
            app.status,
            t!("status.debug_lens_no_executable").to_string()
        );

        app.debug_launch_pending = Some(pending(PendingProgram::Known("p".into())));
        app.debug_prerequisite_finished(2);
        assert_eq!(
            app.status,
            t!(
                "status.debug_target_prerequisite_failed",
                name = "Debug",
                code = 2
            )
            .to_string()
        );
        assert!(!app.dap.is_active());

        // Nothing pending: a finished command changes nothing here.
        app.status.clear();
        app.debug_prerequisite_finished(0);
        app.capture_debug_build_line(r#"{"reason":"compiler-artifact","executable":"/t/x"}"#);
        assert_eq!(app.status, "");
    }

    #[test]
    fn start_or_continue_without_targets_falls_back_and_with_several_picks() {
        let s = Scratch::new("t821-f5");
        let mut app = crate::app::cov4::app_at(s.path());
        app.start_or_continue();
        assert_eq!(app.status, t!("status.debug_no_file").to_string());
        app.open_debug_targets();
        assert_eq!(app.status, t!("status.debug_target_none").to_string());

        std::fs::create_dir_all(s.path().join(".vix")).unwrap();
        std::fs::write(
            s.path().join(".vix/run.toml"),
            "[[debug]]\nname='a'\nadapter='x'\nprogram='a'\n\
             [[debug]]\nname='b'\nadapter='x'\nprogram='b'\n",
        )
        .unwrap();
        app.start_or_continue();
        let open = app.choice_list.as_ref().expect("the picker");
        assert_eq!(open.panel.rows.len(), 2);
        app.choice_list = None;
        // A broken file is reported, not run.
        std::fs::write(s.path().join(".vix/run.toml"), "[[debug]]\nname='a'\n").unwrap();
        let errors = app.messages.items.len();
        app.open_debug_targets();
        assert!(app.choice_list.is_none());
        assert!(app.messages.items.len() > errors);
        app.start_debug_target("a");
        assert!(app.messages.items.len() > errors.saturating_add(1));
    }

    #[test]
    fn an_unknown_target_or_prerequisite_is_reported() {
        let s = Scratch::new("t821-unknown");
        let mut app = crate::app::cov4::app_at(s.path());
        app.settings.debug_adapters = vec![crate::dap::DebugAdapter::new(
            "x",
            Vec::new(),
            vec!["true".into()],
        )];
        std::fs::create_dir_all(s.path().join(".vix")).unwrap();
        std::fs::write(
            s.path().join(".vix/run.toml"),
            "[[debug]]\nname='a'\nadapter='x'\nprogram='a'\nbefore=['nope']\n",
        )
        .unwrap();
        let before = app.messages.items.len();
        app.start_debug_target("missing");
        app.start_debug_target("a");
        assert_eq!(app.messages.items.len(), before.saturating_add(2));
        assert!(app.running_command.is_none());
        assert!(!app.dap.is_active());
    }
}

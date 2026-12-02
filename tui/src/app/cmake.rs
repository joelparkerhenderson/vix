//! CMake projects (T799, `crates/vix-tasks/spec`): **Project → CMake**.
//!
//! Thin wiring over [`crate::tasks::cmake`]: the settings live in the
//! `[cmake]` table of `.vix/project.toml`, the target list comes from the
//! CMake File API reply in the build directory, and every command runs
//! through [`App::run_command`] (output, cancel and problem matching as for
//! any task). The pickers use the shared [`ChoiceList`] overlay.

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

use std::path::{Path, PathBuf};

use super::App;
use super::ide_parity::{ChoiceList, ChoicePurpose};
use crate::tasks::cmake::{self, CmakeSettings, ConfigurePreset, Resolved};
use crate::tasks::lifecycle::LifecycleCommands;
use crate::tasks::run_config::Shell;

/// What a CMake picker chooses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CmakePick {
    /// The configure preset (a `None` row: no preset).
    Preset,
    /// The build type.
    BuildType,
    /// The build target.
    BuildTarget,
    /// The launch target.
    LaunchTarget,
    /// A CTest test to run.
    Test,
}

/// A debug session waiting for its launch target's build to succeed.
#[derive(Debug, Clone)]
pub(crate) struct CmakeDebugLaunch {
    /// The artifact to debug.
    program: PathBuf,
    /// Its arguments, working directory and environment.
    launch: cmake::LaunchSettings,
}

/// A starter `[cmake]` table for **Edit CMake Settings** on a project file
/// that has none.
const SETTINGS_TEMPLATE: &str = "\n# CMake (Project > CMake). Every key is optional.\n\
[cmake]\n# preset = \"dev\"\n# build_type = \"Debug\"\n# build_dir = \"build\"\n# jobs = 8\n\n\
# Arguments, working directory and environment per launch target:\n\
# [cmake.launch.app]\n# args = [\"--verbose\"]\n# cwd = \".\"\n# env = { APP_LOG = \"debug\" }\n";

/// The shell the workspace's commands run in.
fn shell() -> Shell {
    if crate::authority::current().shell_is_posix() {
        Shell::Posix
    } else {
        Shell::Cmd
    }
}

/// `over` with every slot it leaves unset taken from `base`.
fn overlay(over: LifecycleCommands, base: LifecycleCommands) -> LifecycleCommands {
    LifecycleCommands {
        configure: over.configure.or(base.configure),
        compile: over.compile.or(base.compile),
        test: over.test.or(base.test),
        install: over.install.or(base.install),
        package: over.package.or(base.package),
        run: over.run.or(base.run),
    }
}

impl App {
    /// Dispatch a `project.cmake.*` action. Returns `true` if handled.
    pub(super) fn run_cmake_action(&mut self, action: &str) -> bool {
        match action {
            "project.cmake.select_preset" => self.cmake_guarded(Self::cmake_pick_preset),
            "project.cmake.select_build_type" => self.cmake_guarded(Self::cmake_pick_build_type),
            "project.cmake.configure" => self.cmake_guarded(Self::cmake_configure),
            "project.cmake.select_build_target" => {
                self.cmake_guarded(|a| a.cmake_pick_target(CmakePick::BuildTarget));
            }
            "project.cmake.select_launch_target" => {
                self.cmake_guarded(|a| a.cmake_pick_target(CmakePick::LaunchTarget));
            }
            "project.cmake.build" => self.cmake_guarded(|a| {
                a.cmake_run(|r, sh| r.build_command(r.build_target.as_deref(), sh));
            }),
            "project.cmake.clean" => self.cmake_guarded(|a| a.cmake_run(Resolved::clean_command)),
            "project.cmake.install" => {
                self.cmake_guarded(|a| a.cmake_run(Resolved::install_command));
            }
            "project.cmake.test" => {
                self.cmake_guarded(|a| a.cmake_run(|r, sh| r.test_command(None, sh)));
            }
            "project.cmake.select_test" => self.cmake_guarded(Self::cmake_pick_test),
            "project.cmake.test_at_point" => self.cmake_guarded(Self::cmake_test_at_point),
            "project.cmake.run" => self.cmake_guarded(|a| a.cmake_launch(false)),
            "project.cmake.debug" => self.cmake_guarded(|a| a.cmake_launch(true)),
            "project.cmake.edit_settings" => self.cmake_edit_settings(),
            _ => return false,
        }
        true
    }

    /// Run `f` in a CMake workspace; elsewhere say it is not one.
    fn cmake_guarded(&mut self, f: impl FnOnce(&mut Self)) {
        if self.is_cmake_project(&self.root) {
            f(self);
        } else {
            self.status = t!("status.cmake_not_project").to_string();
        }
    }

    /// Whether `dir` holds a `CMakeLists.txt`.
    fn is_cmake_project(&self, dir: &Path) -> bool {
        let _ = self;
        crate::authority::current().is_file(&dir.join(cmake::MARKER))
    }

    /// The workspace's CMake settings, presets (a presets error is reported
    /// and treated as no presets) and the state they resolve to.
    fn cmake_state(&mut self) -> (CmakeSettings, Vec<ConfigurePreset>, Resolved) {
        let settings = cmake::load_settings(&self.root);
        let presets = match cmake::load_presets(&self.root) {
            Ok(p) => p,
            Err(e) => {
                self.messages
                    .error(t!("msg.cmake_presets_error", error = e.to_string()).to_string());
                Vec::new()
            }
        };
        let resolved = Resolved::new(&self.root, &settings, &presets);
        (settings, presets, resolved)
    }

    /// Save `settings` and refresh the status-bar segment; reports a failure.
    fn cmake_save(&mut self, settings: &CmakeSettings) -> bool {
        if let Err(e) = cmake::save_settings(&self.root, settings) {
            self.messages
                .error(t!("msg.cmake_settings_error", error = e.to_string()).to_string());
            return false;
        }
        self.refresh_cmake_segment();
        true
    }

    /// Recompute the CMake status-bar segment (empty outside a CMake project).
    pub(crate) fn refresh_cmake_segment(&mut self) {
        let root = self.root.clone();
        if !self.is_cmake_project(&root) {
            self.cmake_segment.clear();
            return;
        }
        let settings = cmake::load_settings(&root);
        let presets = cmake::load_presets(&root).unwrap_or_default();
        let r = Resolved::new(&root, &settings, &presets);
        let config = match (&r.preset, &r.build_type) {
            (Some(p), Some(bt)) => format!("{}/{bt}", p.name),
            (Some(p), None) => p.name.clone(),
            (None, Some(bt)) => bt.clone(),
            (None, None) => r.build_dir.clone(),
        };
        let none = t!("ui.cmake_none").to_string();
        self.cmake_segment = format!(
            "{}   ",
            t!(
                "ui.cmake_indicator",
                config = config,
                build = r.build_target.as_deref().unwrap_or(cmake::ALL_TARGET),
                launch = r.launch_target.as_deref().unwrap_or(&none)
            )
        );
    }

    /// The status-bar segment naming the CMake configuration and targets.
    pub(crate) fn cmake_status_segment(&self) -> &str {
        &self.cmake_segment
    }

    /// The CMake lifecycle commands for the workspace root, laid over
    /// `base` (the other detected types' defaults): what `project.configure`
    /// and the other lifecycle slots run in a CMake project.
    pub(super) fn cmake_lifecycle_over(&mut self, base: LifecycleCommands) -> LifecycleCommands {
        let (settings, _, r) = self.cmake_state();
        let program = r.launch_target.as_deref().and_then(|t| {
            cmake::load_reply(&r.build_path, r.build_type.as_deref())
                .ok()
                .and_then(|reply| {
                    reply
                        .target(t)
                        .and_then(|x| x.program())
                        .map(Path::to_path_buf)
                })
                .map(|p| (p, settings.launch_settings(t)))
        });
        let own = r.lifecycle(
            program.as_ref().map(|(p, l)| (p.as_path(), l)),
            &self.root,
            shell(),
        );
        overlay(own, base)
    }

    /// Write the File API queries into the build directory, so the next
    /// configure answers them; reports a failure.
    pub(super) fn cmake_prepare_queries(&mut self) {
        let (_, _, r) = self.cmake_state();
        if let Err(e) = cmake::write_queries(&r.build_path) {
            self.messages
                .error(t!("msg.cmake_query_error", error = e.to_string()).to_string());
        }
    }

    /// Run the command `make` builds from the resolved state, as a task.
    fn cmake_run(&mut self, make: impl Fn(&Resolved, Shell) -> String) {
        let (_, _, r) = self.cmake_state();
        let command = make(&r, shell());
        self.run_command(&command);
        let root = self.root.clone();
        self.remember_last_project_run(command, &root, None);
    }

    /// `project.cmake.configure`: write the File API queries, then configure.
    fn cmake_configure(&mut self) {
        self.cmake_prepare_queries();
        self.cmake_run(Resolved::configure_command);
    }

    /// Open a CMake picker over `rows`, each choosing `values`' entry, with
    /// the row of `current` highlighted.
    fn cmake_open_picker(
        &mut self,
        pick: CmakePick,
        title: String,
        rows: Vec<String>,
        values: Vec<Option<String>>,
        current: Option<&str>,
    ) {
        let mut panel =
            vix_choice_list::Panel::new(title, t!("ui.cmake_pick_hint").to_string(), rows);
        if let Some(i) = values.iter().position(|v| v.as_deref() == current) {
            panel.select_index(i);
        }
        self.choice_list = Some(ChoiceList {
            panel,
            purpose: ChoicePurpose::Cmake { pick, values },
        });
    }

    /// `project.cmake.select_preset`: the configure presets, after a "no
    /// preset" row.
    fn cmake_pick_preset(&mut self) {
        let (settings, presets, _) = self.cmake_state();
        let mut rows = vec![t!("ui.cmake_no_preset").to_string()];
        let mut values = vec![None];
        for p in &presets {
            rows.push(p.label());
            values.push(Some(p.name.clone()));
        }
        self.cmake_open_picker(
            CmakePick::Preset,
            t!("ui.cmake_presets").to_string(),
            rows,
            values,
            settings.preset.as_deref(),
        );
    }

    /// `project.cmake.select_build_type`: the four standard build types.
    fn cmake_pick_build_type(&mut self) {
        let settings = cmake::load_settings(&self.root);
        let rows: Vec<String> = cmake::BUILD_TYPES
            .iter()
            .map(|s| (*s).to_string())
            .collect();
        let values = rows.iter().cloned().map(Some).collect();
        self.cmake_open_picker(
            CmakePick::BuildType,
            t!("ui.cmake_build_types").to_string(),
            rows,
            values,
            settings.build_type.as_deref(),
        );
    }

    /// The File API reply for the resolved state, or a status saying to
    /// configure first.
    fn cmake_reply(&mut self, r: &Resolved) -> Option<cmake::Reply> {
        match cmake::load_reply(&r.build_path, r.build_type.as_deref()) {
            Ok(reply) => Some(reply),
            Err(cmake::CmakeError::NoReply) => {
                self.status = t!("status.cmake_configure_first").to_string();
                None
            }
            Err(e) => {
                self.messages
                    .error(t!("msg.cmake_reply_error", error = e.to_string()).to_string());
                None
            }
        }
    }

    /// `project.cmake.select_build_target` / `select_launch_target`.
    fn cmake_pick_target(&mut self, pick: CmakePick) {
        let (_, _, r) = self.cmake_state();
        let Some(reply) = self.cmake_reply(&r) else {
            return;
        };
        let (rows, values, current, title): (Vec<String>, Vec<Option<String>>, _, _) =
            if pick == CmakePick::LaunchTarget {
                let targets = reply.launch_choices();
                if targets.is_empty() {
                    self.status = t!("status.cmake_no_executables").to_string();
                    return;
                }
                (
                    targets.iter().map(|t| t.label()).collect(),
                    targets.iter().map(|t| Some(t.name.clone())).collect(),
                    r.launch_target.clone(),
                    t!("ui.cmake_launch_targets").to_string(),
                )
            } else {
                let names = reply.build_choices();
                let rows = names
                    .iter()
                    .map(|n| match reply.target(n) {
                        Some(t) => t.label(),
                        None => t!("ui.cmake_all_target").to_string(),
                    })
                    .collect();
                (
                    rows,
                    names.into_iter().map(Some).collect(),
                    Some(
                        r.build_target
                            .clone()
                            .unwrap_or_else(|| cmake::ALL_TARGET.to_string()),
                    ),
                    t!("ui.cmake_build_targets").to_string(),
                )
            };
        self.cmake_open_picker(pick, title, rows, values, current.as_deref());
    }

    /// `project.cmake.select_test`: the CTest tests; choosing one runs it.
    fn cmake_pick_test(&mut self) {
        let (_, _, r) = self.cmake_state();
        let tests = cmake::list_tests(&r.build_path);
        if tests.is_empty() {
            self.status = t!("status.cmake_no_tests").to_string();
            return;
        }
        let values = tests.iter().cloned().map(Some).collect();
        self.cmake_open_picker(
            CmakePick::Test,
            t!("ui.cmake_tests").to_string(),
            tests,
            values,
            None,
        );
    }

    /// A CMake picker row was chosen.
    pub(super) fn cmake_chosen(&mut self, pick: CmakePick, value: Option<String>) {
        let mut settings = cmake::load_settings(&self.root);
        let shown = value
            .clone()
            .unwrap_or_else(|| t!("ui.cmake_none").to_string());
        let status = match pick {
            CmakePick::Preset => {
                settings.preset = value;
                t!("status.cmake_preset_set", name = shown)
            }
            CmakePick::BuildType => {
                settings.build_type = value;
                t!("status.cmake_build_type_set", name = shown)
            }
            CmakePick::BuildTarget => {
                settings.set_build_target(value.as_deref().unwrap_or(cmake::ALL_TARGET));
                t!("status.cmake_build_target_set", name = shown)
            }
            CmakePick::LaunchTarget => {
                let Some(name) = value else { return };
                settings.set_launch_target(&name);
                t!("status.cmake_launch_target_set", name = name)
            }
            CmakePick::Test => {
                let Some(name) = value else { return };
                let regex = Resolved::exact_test_regex(&name);
                self.cmake_run(|r, sh| r.test_command(Some(&regex), sh));
                return;
            }
        };
        if self.cmake_save(&settings) {
            self.status = status.to_string();
        }
    }

    /// `project.cmake.test_at_point`: run the GoogleTest, Catch2/doctest or
    /// Boost.Test case at the cursor through `ctest -R`.
    fn cmake_test_at_point(&mut self) {
        let Some(tab) = self.editor.active_tab() else {
            self.status = t!("status.project_test_no_file").to_string();
            return;
        };
        let ext = tab
            .path
            .as_ref()
            .and_then(|p| p.extension())
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_string();
        let found = if cmake::knows_tests_in(&ext) {
            let text = tab.text();
            let lines: Vec<&str> = text.lines().collect();
            cmake::test_name_at(&lines, tab.editor.cursor_line())
        } else {
            None
        };
        let Some(case) = found else {
            self.status = t!("status.project_no_test_at_point").to_string();
            return;
        };
        self.cmake_run(|r, sh| r.test_command(Some(&case.regex), sh));
    }

    /// `project.cmake.run` / `project.cmake.debug`: build the launch target,
    /// then start its artifact as a task, or under the debugger.
    fn cmake_launch(&mut self, debug: bool) {
        let (settings, _, r) = self.cmake_state();
        let Some(target) = r.launch_target.clone() else {
            self.status = t!("status.cmake_no_launch_target").to_string();
            return;
        };
        let Some(reply) = self.cmake_reply(&r) else {
            return;
        };
        let Some(program) = reply
            .target(&target)
            .and_then(|t| t.program())
            .map(Path::to_path_buf)
        else {
            self.status = t!("status.cmake_launch_missing", name = target).to_string();
            return;
        };
        let launch = settings.launch_settings(&target);
        if debug {
            let build = r.build_command(Some(&target), shell());
            self.run_command(&build);
            if self.running_command.is_some() {
                self.cmake_debug_after_build = Some(CmakeDebugLaunch { program, launch });
                self.status = t!("status.cmake_debug_building", name = target).to_string();
            }
        } else {
            let command = r.run_command(&target, &program, &launch, &self.root, shell());
            self.run_command(&command);
            let root = self.root.clone();
            self.remember_last_project_run(command, &root, None);
        }
    }

    /// Called when a command finishes: start the debug session a
    /// `project.cmake.debug` build was waiting for, if the build succeeded.
    pub(super) fn cmake_command_finished(&mut self, exit_code: i32) {
        let Some(pending) = self.cmake_debug_after_build.take() else {
            return;
        };
        if exit_code != 0 {
            return;
        }
        let adapter = ["cpp", "c", "cc", "cxx"]
            .iter()
            .find_map(|ext| self.adapter_for(&Path::new("main").with_extension(ext)));
        let Some(adapter) = adapter else {
            self.status = t!("status.debug_no_adapter").to_string();
            return;
        };
        let cwd = cmake::launch_cwd(&pending.launch, &self.root);
        let mut extra = serde_json::Map::new();
        extra.insert(
            "args".to_string(),
            serde_json::Value::Array(
                pending
                    .launch
                    .args
                    .iter()
                    .cloned()
                    .map(serde_json::Value::String)
                    .collect(),
            ),
        );
        extra.insert(
            "cwd".to_string(),
            serde_json::Value::String(cwd.to_string_lossy().into_owned()),
        );
        if !pending.launch.env.is_empty() {
            extra.insert(
                "env".to_string(),
                serde_json::Value::Object(
                    pending
                        .launch
                        .env
                        .iter()
                        .map(|(k, v)| (k.clone(), serde_json::Value::String(v.clone())))
                        .collect(),
                ),
            );
        }
        let bps = self.breakpoint_map();
        let program = pending.program.to_string_lossy().into_owned();
        if self.dap.start_launch_with(&adapter, &program, bps, extra) {
            self.dap_view.clear();
            self.visible.set(crate::app::Visible::DEBUG_PANEL, true);
            self.status = t!("status.debug_started").to_string();
        } else {
            self.status = super::lsp_dap::debug_failed_status(&adapter);
        }
    }

    /// `project.cmake.edit_settings`: open `.vix/project.toml`, adding a
    /// commented `[cmake]` starter when it has no such table.
    fn cmake_edit_settings(&mut self) {
        let path = cmake::project_file(&self.root);
        let auth = crate::authority::current();
        let old = auth.read_to_string(&path).unwrap_or_default();
        if !old.contains("[cmake") {
            let made = auth
                .create_dir_all(&self.root.join(".vix"))
                .and_then(|()| auth.write(&path, format!("{old}{SETTINGS_TEMPLATE}").as_bytes()));
            if let Err(e) = made {
                self.messages
                    .error(t!("msg.command_failed", error = e).to_string());
                return;
            }
        }
        self.open_path(&path, false);
        self.focus = super::Focus::Editor;
    }

    /// The `clangd` arguments for this workspace: `--compile-commands-dir`
    /// at the CMake build directory, when the root is a CMake project.
    pub(crate) fn cmake_clangd_args(&self) -> Vec<String> {
        if !self.is_cmake_project(&self.root) {
            return Vec::new();
        }
        let settings = cmake::load_settings(&self.root);
        let presets = cmake::load_presets(&self.root).unwrap_or_default();
        let r = Resolved::new(&self.root, &settings, &presets);
        cmake::clangd_args(&r.build_path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::cov4::{app_at, buffer_with, temp};

    fn write_reply(build: &Path, with_exe: bool) {
        let reply = build.join(".cmake/api/v1/reply");
        std::fs::create_dir_all(&reply).unwrap();
        std::fs::write(
            reply.join("index-2026-01-01T00-00-00-0000.json"),
            r#"{"objects":[{"kind":"codemodel","version":{"major":2},"jsonFile":"codemodel-v2.json"}]}"#,
        )
        .unwrap();
        let targets = if with_exe {
            r#"[{"name":"app","jsonFile":"target-app.json"},{"name":"libfoo","jsonFile":"target-lib.json"}]"#
        } else {
            r#"[{"name":"libfoo","jsonFile":"target-lib.json"}]"#
        };
        std::fs::write(
            reply.join("codemodel-v2.json"),
            format!(r#"{{"configurations":[{{"name":"Debug","targets":{targets}}}]}}"#),
        )
        .unwrap();
        if with_exe {
            std::fs::write(
                reply.join("target-app.json"),
                r#"{"name":"app","type":"EXECUTABLE","artifacts":[{"path":"bin/app"}]}"#,
            )
            .unwrap();
        }
        std::fs::write(
            reply.join("target-lib.json"),
            r#"{"name":"libfoo","type":"STATIC_LIBRARY","artifacts":[{"path":"lib/libfoo.a"}]}"#,
        )
        .unwrap();
    }

    #[test]
    #[allow(
        clippy::too_many_lines,
        reason = "one coverage sweep over a single App"
    )]
    fn cmake_actions_presets_reply_lifecycle_and_errors() {
        let dir = temp("cmake-full");
        let mut app = app_at(&dir);

        // Non-CMake workspace: guarded actions say not a CMake project.
        assert!(!app.run_cmake_action("project.cmake.unknown"));
        assert!(app.run_cmake_action("project.cmake.configure"));
        assert_eq!(app.status, t!("status.cmake_not_project").to_string());
        assert_eq!(app.cmake_clangd_args(), [] as [std::string::String; 0]);
        app.refresh_cmake_segment();
        assert_eq!(app.cmake_status_segment(), "");

        // Turn into a CMake project with malformed presets first to hit the error branch.
        std::fs::write(
            dir.join("CMakeLists.txt"),
            "cmake_minimum_required(VERSION 3.20)\n",
        )
        .unwrap();
        std::fs::write(dir.join("CMakePresets.json"), "{ not json").unwrap();
        let (_, presets, _) = app.cmake_state();
        assert_eq!(presets, [] as [vix_tasks::cmake::ConfigurePreset; 0]);
        assert!(!app.messages.items.is_empty());

        // Valid presets + segment variants (None/None, None/Some, Some/None, Some/Some).
        std::fs::write(
            dir.join("CMakePresets.json"),
            r#"{"version":3,"configurePresets":[{"name":"dev","binaryDir":"${sourceDir}/build"}]}"#,
        )
        .unwrap();
        app.refresh_cmake_segment();
        assert_ne!(app.cmake_status_segment(), "");
        assert_ne!(app.cmake_clangd_args(), [] as [std::string::String; 0]);

        // Pick build type & preset via cmake_chosen.
        app.cmake_chosen(CmakePick::BuildType, Some("Debug".to_string()));
        assert_ne!(app.cmake_status_segment(), "");
        app.cmake_chosen(CmakePick::Preset, Some("dev".to_string()));
        app.cmake_chosen(CmakePick::BuildTarget, Some("app".to_string()));
        app.cmake_chosen(CmakePick::LaunchTarget, None);
        app.cmake_chosen(CmakePick::LaunchTarget, Some("app".to_string()));
        app.cmake_chosen(CmakePick::Test, None);

        // No reply yet -> configure_first status.
        assert!(app.run_cmake_action("project.cmake.select_build_target"));
        assert_eq!(app.status, t!("status.cmake_configure_first").to_string());
        assert!(app.run_cmake_action("project.cmake.run"));
        assert_eq!(app.status, t!("status.cmake_configure_first").to_string());

        // Corrupt reply -> error message.
        let reply = dir.join("build/.cmake/api/v1/reply");
        std::fs::create_dir_all(&reply).unwrap();
        std::fs::write(reply.join("index-1.json"), "{bad").unwrap();
        assert!(app.run_cmake_action("project.cmake.select_launch_target"));

        // Reply with no executables -> no_executables status.
        std::fs::remove_dir_all(&reply).unwrap();
        write_reply(&dir.join("build"), false);
        assert!(app.run_cmake_action("project.cmake.select_launch_target"));
        assert_eq!(app.status, t!("status.cmake_no_executables").to_string());
        // Launch target missing from reply -> launch_missing status.
        assert!(app.run_cmake_action("project.cmake.run"));
        assert_eq!(
            app.status,
            t!("status.cmake_launch_missing", name = "app").to_string()
        );

        // Full reply with executable -> pickers, lifecycle, run, and debug.
        write_reply(&dir.join("build"), true);
        let lc = app.cmake_lifecycle_over(LifecycleCommands::default());
        assert!(lc.run.is_some());
        assert!(app.run_cmake_action("project.cmake.select_build_target"));
        assert!(app.choice_list.is_some());
        assert!(app.run_cmake_action("project.cmake.select_launch_target"));
        assert!(app.choice_list.is_some());
        assert!(app.run_cmake_action("project.cmake.select_preset"));
        assert!(app.run_cmake_action("project.cmake.select_build_type"));
        assert!(app.run_cmake_action("project.cmake.select_test"));
        assert_eq!(app.status, t!("status.cmake_no_tests").to_string());
    }

    #[test]
    fn cmake_test_debug_and_settings_errors() {
        let dir = temp("cmake-full-2");
        let mut app = app_at(&dir);
        std::fs::write(
            dir.join("CMakeLists.txt"),
            "cmake_minimum_required(VERSION 3.20)\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("CMakePresets.json"),
            r#"{"version":3,"configurePresets":[{"name":"dev","binaryDir":"${sourceDir}/build"}]}"#,
        )
        .unwrap();
        app.cmake_chosen(CmakePick::Preset, Some("dev".to_string()));
        app.cmake_chosen(CmakePick::LaunchTarget, Some("app".to_string()));
        write_reply(&dir.join("build"), true);

        // CMake test_at_point: no file, non-C++, C++ without test, C++ with TEST().
        app.editor.tabs.clear();
        assert!(app.run_cmake_action("project.cmake.test_at_point"));
        assert_eq!(app.status, t!("status.project_test_no_file").to_string());
        let txt = dir.join("notes.txt");
        std::fs::write(&txt, "hello\n").unwrap();
        app.open_path(&txt, false);
        assert!(app.run_cmake_action("project.cmake.test_at_point"));
        assert_eq!(
            app.status,
            t!("status.project_no_test_at_point").to_string()
        );
        let cpp = dir.join("test.cpp");
        std::fs::write(&cpp, "TEST(Math, Adds) {\n  return;\n}\n").unwrap();
        app.open_path(&cpp, false);
        buffer_with(&mut app, "TEST(Math, Adds) {\n  return;\n}\n", 5);
        assert!(app.run_cmake_action("project.cmake.test_at_point"));
        app.cancel_command();

        // Configure, test selection, run, and debug launch + command_finished.
        assert!(app.run_cmake_action("project.cmake.configure"));
        app.cancel_command();
        app.cmake_chosen(CmakePick::Test, Some("Math.Adds".to_string()));
        app.cancel_command();
        assert!(app.run_cmake_action("project.cmake.run"));
        app.cancel_command();
        assert!(app.run_cmake_action("project.cmake.debug"));
        app.cancel_command();

        // Exercise cmake_command_finished: none, non-zero exit, missing adapter,
        // and configured adapter (with args & env) failing to spawn.
        app.cmake_debug_after_build = None;
        app.cmake_command_finished(0);
        let make_pending = || {
            let mut launch = cmake::LaunchSettings::default();
            launch.args = vec!["--flag".to_string()];
            launch.env.insert("FOO".to_string(), "BAR".to_string());
            CmakeDebugLaunch {
                program: dir.join("build/bin/app"),
                launch,
            }
        };
        app.cmake_debug_after_build = Some(make_pending());
        app.cmake_command_finished(1);
        assert!(app.cmake_debug_after_build.is_none());

        app.settings.debug_adapters.clear();
        app.cmake_debug_after_build = Some(make_pending());
        app.cmake_command_finished(0);
        assert_eq!(app.status, t!("status.debug_no_adapter").to_string());

        let da = vix_settings::DebugAdapter::new(
            "lldb",
            vec!["cpp".to_string()],
            vec!["/nonexistent-vix-dap-adapter-for-test".to_string()],
        );
        app.settings.debug_adapters.push(da);
        app.cmake_debug_after_build = Some(make_pending());
        app.cmake_command_finished(0);
        assert_eq!(
            app.status,
            t!(
                "status.debug_failed_command",
                command = "/nonexistent-vix-dap-adapter-for-test"
            )
            .to_string()
        );

        // Edit settings (creates starter, then re-opens existing).
        assert!(app.run_cmake_action("project.cmake.edit_settings"));
        assert!(dir.join(".vix/project.toml").is_file());
    }

    #[test]
    fn l1_cmake_blocked_settings_and_live_dap_start() {
        // Error branches when `.vix` and `build` are regular files.
        let blocked = temp("cmake-blocked");
        std::fs::write(blocked.join("CMakeLists.txt"), "").unwrap();
        std::fs::write(blocked.join(".vix"), "file-not-dir").unwrap();
        std::fs::write(blocked.join("build"), "file-not-dir").unwrap();
        let mut bapp = app_at(&blocked);
        assert!(!bapp.cmake_save(&CmakeSettings::default()));
        bapp.cmake_chosen(CmakePick::BuildType, Some("Release".to_string()));
        bapp.cmake_prepare_queries();
        assert!(bapp.run_cmake_action("project.cmake.edit_settings"));

        // cmake_command_finished with empty env and a spawnable adapter (L515, L519-521)
        #[cfg(all(unix, feature = "dap"))]
        {
            let dir = temp("cmake-live-dap");
            let mut app = app_at(&dir);
            app.settings.debug_adapters.clear();
            app.settings
                .debug_adapters
                .push(vix_settings::DebugAdapter::new(
                    "lldb",
                    vec!["cpp".to_string()],
                    vec!["/bin/sleep".to_string(), "10".to_string()],
                ));
            app.cmake_debug_after_build = Some(CmakeDebugLaunch {
                program: dir.join("build/bin/app"),
                launch: cmake::LaunchSettings::default(),
            });
            app.cmake_command_finished(0);
            assert_eq!(app.status, t!("status.debug_started").to_string());
            app.dap.stop();
        }
    }
}

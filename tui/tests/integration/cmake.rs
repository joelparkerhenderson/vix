//! CMake projects (T799, `crates/vix-tasks/spec`) through the real `App`:
//! Project → CMake's pickers, the `[cmake]` settings they persist, the
//! status-bar segment, and the commands the lifecycle slots and the CMake
//! actions run. The File API reply is a fixture written into the build
//! directory, so nothing here needs CMake installed; the commands run (and
//! fail harmlessly when `cmake` is absent) through the ordinary task runner.

use super::common::*;
use vix::tasks::cmake;

fn enter() -> KeyEvent {
    keycode(KeyCode::Enter)
}

/// A CMake workspace with a `dev` preset building into `out/dev`, whose
/// File API reply lists `app` (executable), `core` (library) and `docs`
/// (utility), and whose CTest file lists two tests.
fn cmake_workspace(tag: &str) -> (App, PathBuf) {
    let dir = unique_dir(tag);
    let _ = fs::remove_dir_all(dir.join(".vix"));
    let _ = fs::remove_dir_all(dir.join("out"));
    fs::write(dir.join("CMakeLists.txt"), "project(demo CXX)\n").unwrap();
    fs::write(
        dir.join("CMakePresets.json"),
        r#"{"version":3,"configurePresets":[
             {"name":"dev","displayName":"Developer","binaryDir":"${sourceDir}/out/dev"}]}"#,
    )
    .unwrap();
    let reply = dir.join("out/dev/.cmake/api/v1/reply");
    fs::create_dir_all(&reply).unwrap();
    let files = [
        (
            "index-1.json",
            r#"{"objects":[{"kind":"codemodel","jsonFile":"cm.json"},{"kind":"cache","jsonFile":"cache.json"}]}"#,
        ),
        (
            "cm.json",
            r#"{"configurations":[{"name":"Debug","targets":[
                 {"name":"app","jsonFile":"t-app.json"},
                 {"name":"core","jsonFile":"t-core.json"},
                 {"name":"docs","jsonFile":"t-docs.json"}]}]}"#,
        ),
        (
            "t-app.json",
            r#"{"name":"app","type":"EXECUTABLE","artifacts":[{"path":"app"}],"sources":[{"path":"main.cpp"}]}"#,
        ),
        (
            "t-core.json",
            r#"{"name":"core","type":"STATIC_LIBRARY","artifacts":[{"path":"libcore.a"}]}"#,
        ),
        ("t-docs.json", r#"{"name":"docs","type":"UTILITY"}"#),
        ("cache.json", r#"{"entries":[]}"#),
    ];
    for (name, body) in files {
        fs::write(reply.join(name), body).unwrap();
    }
    fs::write(
        dir.join("out/dev/CTestTestfile.cmake"),
        "add_test([=[smoke]=] \"app\")\nadd_test(unit \"u\")\n",
    )
    .unwrap();
    let app = app_at(&dir);
    (app, dir)
}

fn rows(app: &App) -> Vec<String> {
    app.choice_list
        .as_ref()
        .expect("a picker is open")
        .panel
        .rows
        .clone()
}

/// Wait for the running command to finish (its `[exit N]` line).
fn wait_done(app: &mut App) {
    wait_until(
        app,
        App::poll_command,
        |a| a.bottom_dock.lines.iter().any(|l| l.starts_with("[exit ")),
        Duration::from_secs(20),
    );
}

#[test]
fn pickers_choose_preset_and_targets_and_persist_them() {
    let (mut app, dir) = cmake_workspace("t799-pick");
    app.run_action("project.cmake.select_preset");
    let r = rows(&app);
    assert_eq!(r.len(), 2, "{r:?}");
    assert_eq!(r[1], "dev  -  Developer");
    app.on_key(keycode(KeyCode::Down));
    app.on_key(enter());
    assert!(app.choice_list.is_none());
    assert_eq!(cmake::load_settings(&dir).preset.as_deref(), Some("dev"));

    app.run_action("project.cmake.select_build_type");
    assert_eq!(
        rows(&app),
        ["Debug", "Release", "RelWithDebInfo", "MinSizeRel"]
    );
    app.on_key(keycode(KeyCode::Down));
    app.on_key(enter());
    assert_eq!(
        cmake::load_settings(&dir).build_type.as_deref(),
        Some("Release")
    );

    app.run_action("project.cmake.select_build_target");
    let r = rows(&app);
    assert_eq!(r.len(), 4, "all + app + core + docs: {r:?}");
    assert_eq!(r[1], "app  (executable)");
    assert_eq!(r[2], "core  (library)");
    assert_eq!(r[3], "docs  (utility)");
    // "all" is highlighted first; choose core.
    app.on_key(keycode(KeyCode::Down));
    app.on_key(keycode(KeyCode::Down));
    app.on_key(enter());

    app.run_action("project.cmake.select_launch_target");
    assert_eq!(rows(&app), ["app  (executable)"]);
    app.on_key(enter());

    let s = cmake::load_settings(&dir);
    assert_eq!(s.choice().build.as_deref(), Some("core"));
    assert_eq!(s.choice().launch.as_deref(), Some("app"));
    let text = fs::read_to_string(dir.join(".vix/project.toml")).unwrap();
    assert!(text.contains("[cmake.targets.dev]"), "{text}");

    let seg = app.cmake_status_segment().to_string();
    assert!(seg.contains("dev/Release"), "{seg}");
    assert!(seg.contains("core"), "{seg}");
    assert!(seg.contains("app"), "{seg}");

    // Reopening the build-target picker highlights the saved choice.
    app.run_action("project.cmake.select_build_target");
    assert_eq!(app.choice_list.as_ref().unwrap().panel.selected, 2);
    app.on_key(esc());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn lifecycle_slots_resolve_to_the_cmake_commands() {
    let (mut app, dir) = cmake_workspace("t799-life");
    let mut s = cmake::CmakeSettings::default();
    s.preset = Some("dev".into());
    s.set_build_target("core");
    cmake::save_settings(&dir, &s).unwrap();

    app.run_action("project.configure");
    let p = app.prompt.as_ref().expect("the configure prompt opens");
    assert_eq!(
        p.input,
        "cmake --preset dev -DCMAKE_EXPORT_COMPILE_COMMANDS=ON"
    );
    assert!(
        dir.join("out/dev/.cmake/api/v1/query/codemodel-v2")
            .is_file(),
        "configure writes the File API queries first"
    );
    app.on_key(esc());
    app.run_action("project.compile");
    assert_eq!(
        app.prompt.as_ref().unwrap().input,
        "cmake --build out/dev --target core -j"
    );
    app.on_key(esc());
    app.run_action("project.test");
    assert_eq!(
        app.prompt.as_ref().unwrap().input,
        "ctest --test-dir out/dev --output-on-failure"
    );
    app.on_key(esc());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cmake_actions_run_through_the_task_runner() {
    let (mut app, dir) = cmake_workspace("t799-run");
    app.run_action("project.cmake.build");
    assert_eq!(
        app.bottom_dock.lines.first().map(String::as_str),
        Some("$ cmake --build build -j"),
        "without a preset the build directory is ./build"
    );
    wait_done(&mut app);

    // Run needs a launch target first.
    app.run_action("project.cmake.run");
    assert!(!app.bottom_dock.lines.iter().any(|l| l.contains("&& cd")));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn run_builds_the_launch_target_then_starts_it() {
    let (mut app, dir) = cmake_workspace("t799-launch");
    let mut s = cmake::CmakeSettings::default();
    s.preset = Some("dev".into());
    s.set_launch_target("app");
    s.launch
        .insert("app".into(), cmake::LaunchSettings::default());
    cmake::save_settings(&dir, &s).unwrap();
    app.run_action("project.cmake.run");
    let first = app.bottom_dock.lines.first().cloned().unwrap_or_default();
    assert!(
        first.starts_with("$ cmake --build out/dev --target app -j && cd "),
        "{first}"
    );
    let app_end = if cfg!(windows) {
        "/out/dev\\app\""
    } else {
        "/out/dev/app"
    };
    assert!(first.ends_with(app_end), "{first}");
    wait_done(&mut app);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn tests_are_listed_and_the_case_at_the_cursor_runs() {
    let (mut app, dir) = cmake_workspace("t799-tests");
    let mut s = cmake::CmakeSettings::default();
    s.preset = Some("dev".into());
    cmake::save_settings(&dir, &s).unwrap();
    app.run_action("project.cmake.select_test");
    assert_eq!(rows(&app), ["smoke", "unit"]);
    app.on_key(esc());

    let src = dir.join("math_test.cpp");
    fs::write(&src, "TEST(Math, Adds) {\n  EXPECT_EQ(2, 1 + 1);\n}\n").unwrap();
    app.open_initial(&src);
    app.run_action("cursor_down");
    app.run_action("project.cmake.test_at_point");
    let first = app.bottom_dock.lines.first().cloned().unwrap_or_default();
    // `cmd.exe` quotes with `"`, a POSIX shell with `'`.
    let quote = if cfg!(windows) { '"' } else { '\'' };
    assert_eq!(
        first,
        format!(
            "$ ctest --test-dir out/dev --output-on-failure -R {quote}Math\\.Adds(/[0-9]+)?${quote}"
        )
    );
    wait_done(&mut app);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn outside_a_cmake_project_nothing_runs_and_clangd_is_untouched() {
    let dir = unique_dir("t799-none");
    let _ = fs::remove_file(dir.join("CMakeLists.txt"));
    let mut app = app_at(&dir);
    app.run_action("project.cmake.build");
    app.run_action("project.cmake.select_preset");
    assert!(app.choice_list.is_none());
    assert_eq!(app.bottom_dock.lines.len(), 0);
    assert_ne!(app.status, "");
    assert_eq!(app.cmake_clangd_args(), Vec::<String>::new());
    assert_eq!(app.cmake_status_segment(), "");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn clangd_reads_the_build_directory_and_settings_open_for_editing() {
    let (mut app, dir) = cmake_workspace("t799-clangd");
    let args = app.cmake_clangd_args();
    assert_eq!(args.len(), 1);
    assert!(args[0].starts_with("--compile-commands-dir="));
    assert!(args[0].ends_with("build"), "{args:?}");
    app.run_action("project.cmake.edit_settings");
    let text = fs::read_to_string(dir.join(".vix/project.toml")).unwrap();
    assert!(text.contains("[cmake]"), "{text}");
    let tab = app.editor.active_tab().unwrap();
    assert!(
        tab.path
            .as_ref()
            .is_some_and(|p| p.ends_with("project.toml"))
    );
    // The commented starter parses as no settings.
    assert_eq!(cmake::load_settings(&dir), cmake::CmakeSettings::default());
    let _ = fs::remove_dir_all(&dir);
}

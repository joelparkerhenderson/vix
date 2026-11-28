//! CMake support against a stub `cmake` (T799): a shell script standing in
//! for CMake that writes a File API reply, so presets, configure, target
//! listing and selection are tested without CMake installed; and an opt-in
//! run against a real `cmake`, skipped when it is not on `PATH`.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::Command;

use vix_tasks::cmake::{self, CmakeSettings, Resolved, TargetKind};
use vix_tasks::run_config::Shell;

/// A fresh empty directory unique to `tag` in this process.
fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vix-cmake-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("scratch: {e}"));
    dir
}

/// The stub: logs its arguments, finds the build directory (`-B dir`, or
/// `out/<preset>` for `--preset`), and, as real CMake does, answers only
/// the File API queries that exist.
const STUB: &str = r#"#!/bin/sh
echo "$@" >> "$STUB_LOG"
build=""
prev=""
for a in "$@"; do
  case "$prev" in
    -B) build="$a" ;;
    --preset) [ -z "$build" ] && build="out/$a" ;;
  esac
  prev="$a"
done
[ -n "$build" ] || exit 0
q="$build/.cmake/api/v1/query"
r="$build/.cmake/api/v1/reply"
[ -f "$q/codemodel-v2" ] || exit 0
mkdir -p "$r" "$build/tests"
cat > "$r/index-2026-01-01T00-00-00-0000.json" <<'EOF'
{"objects":[{"kind":"codemodel","jsonFile":"codemodel-v2-1.json"},
            {"kind":"cache","jsonFile":"cache-v2-1.json"}]}
EOF
cat > "$r/index-2025-01-01T00-00-00-0000.json" <<'EOF'
{"objects":[]}
EOF
cat > "$r/codemodel-v2-1.json" <<'EOF'
{"configurations":[{"name":"Debug","targets":[
  {"name":"app","jsonFile":"target-app.json"},
  {"name":"core","jsonFile":"target-core.json"},
  {"name":"docs","jsonFile":"target-docs.json"}]}]}
EOF
cat > "$r/target-app.json" <<'EOF'
{"name":"app","type":"EXECUTABLE","artifacts":[{"path":"app"}],"sources":[{"path":"src/main.cpp"}]}
EOF
cat > "$r/target-core.json" <<'EOF'
{"name":"core","type":"STATIC_LIBRARY","artifacts":[{"path":"libcore.a"}],"sources":[{"path":"src/core.cpp"}]}
EOF
cat > "$r/target-docs.json" <<'EOF'
{"name":"docs","type":"UTILITY","sources":[]}
EOF
cat > "$r/cache-v2-1.json" <<'EOF'
{"entries":[{"name":"CMAKE_BUILD_TYPE","value":"Debug","type":"STRING"},
            {"name":"CMAKE_EXPORT_COMPILE_COMMANDS","value":"ON","type":"BOOL"}]}
EOF
printf 'add_test([=[smoke]=] "app")\nsubdirs("tests")\n' > "$build/CTestTestfile.cmake"
printf 'add_test(unit_math "u")\nadd_test(unit_io "u")\n' > "$build/tests/CTestTestfile.cmake"
echo '[]' > "$build/compile_commands.json"
"#;

/// Install the stub as `cmake` in `dir/bin`; returns the bin directory.
fn install_stub(dir: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let bin = dir.join("bin");
    let path = bin.join("cmake");
    std::fs::create_dir_all(&bin)
        .and_then(|()| std::fs::write(&path, STUB))
        .and_then(|()| std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)))
        .unwrap_or_else(|e| panic!("stub: {e}"));
    bin
}

/// Run `line` with `sh -c` in `dir`, the stub first on `PATH`.
fn sh(dir: &Path, bin: &Path, line: &str) {
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let status = Command::new("sh")
        .arg("-c")
        .arg(line)
        .current_dir(dir)
        .env("PATH", path)
        .env("STUB_LOG", dir.join("stub.log"))
        .status()
        .unwrap_or_else(|e| panic!("sh: {e}"));
    assert!(status.success(), "{line}");
}

#[test]
fn stub_configure_lists_targets_and_tests_and_selection_persists() {
    let dir = scratch("stub");
    let bin = install_stub(&dir);
    std::fs::write(dir.join("CMakeLists.txt"), "project(x)\n").unwrap();
    std::fs::write(
        dir.join("CMakePresets.json"),
        r#"{"version":3,"configurePresets":[
             {"name":"dev","binaryDir":"${sourceDir}/out/${presetName}",
              "cacheVariables":{"CMAKE_BUILD_TYPE":"Debug"}}]}"#,
    )
    .unwrap();
    let presets = cmake::load_presets(&dir).unwrap();
    assert_eq!(presets.len(), 1);

    // Choose the preset; persist it.
    let mut settings = cmake::load_settings(&dir);
    settings.preset = Some("dev".into());
    cmake::save_settings(&dir, &settings).unwrap();
    let r = Resolved::new(&dir, &cmake::load_settings(&dir), &presets);
    assert_eq!(r.build_dir, "out/dev");

    // Before the queries exist, configure writes no reply.
    sh(&dir, &bin, &r.configure_command(Shell::Posix));
    assert!(matches!(
        cmake::load_reply(&r.build_path, None),
        Err(cmake::CmakeError::NoReply)
    ));
    cmake::write_queries(&r.build_path).unwrap();
    sh(&dir, &bin, &r.configure_command(Shell::Posix));
    let log = std::fs::read_to_string(dir.join("stub.log")).unwrap();
    assert!(
        log.lines().all(
            |l| l == "--preset dev -DCMAKE_BUILD_TYPE=Debug -DCMAKE_EXPORT_COMPILE_COMMANDS=ON"
        ),
        "{log}"
    );

    let reply = cmake::load_reply(&r.build_path, Some("Debug")).unwrap();
    assert_eq!(reply.configurations, ["Debug"]);
    assert_eq!(reply.build_choices(), ["all", "app", "core", "docs"]);
    let launch: Vec<_> = reply
        .launch_choices()
        .iter()
        .map(|t| t.name.clone())
        .collect();
    assert_eq!(launch, ["app"]);
    let app = reply.target("app").unwrap();
    assert_eq!(app.kind, TargetKind::Executable);
    assert_eq!(app.sources, ["src/main.cpp"]);
    assert_eq!(app.program(), Some(r.build_path.join("app").as_path()));
    assert_eq!(reply.target("docs").unwrap().kind, TargetKind::Utility);
    assert_eq!(
        reply.cache_value("CMAKE_EXPORT_COMPILE_COMMANDS"),
        Some("ON")
    );
    assert_eq!(
        cmake::list_tests(&r.build_path),
        ["smoke", "unit_math", "unit_io"]
    );

    // Select targets; the choice is per preset and survives a reload.
    let mut settings = cmake::load_settings(&dir);
    settings.set_build_target("core");
    settings.set_launch_target("app");
    cmake::save_settings(&dir, &settings).unwrap();
    let back = cmake::load_settings(&dir);
    assert_eq!(back.choice().build.as_deref(), Some("core"));
    assert_eq!(back.choice().launch.as_deref(), Some("app"));
    let text = std::fs::read_to_string(cmake::project_file(&dir)).unwrap();
    assert!(text.contains("[cmake.targets.dev]"), "{text}");
    let mut other = back;
    other.preset = None;
    assert_eq!(other.choice(), cmake::TargetChoice::default());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn real_cmake_writes_a_file_api_reply() {
    let Ok(out) = Command::new("cmake").arg("--version").output() else {
        // Not installed: nothing to check.
        return;
    };
    if !out.status.success() {
        return;
    }
    let dir = scratch("real");
    std::fs::write(
        dir.join("CMakeLists.txt"),
        "cmake_minimum_required(VERSION 3.14)\nproject(demo LANGUAGES NONE)\n\
         add_custom_target(hello COMMAND \"${CMAKE_COMMAND}\" -E echo hi)\n\
         enable_testing()\nadd_test(NAME smoke COMMAND \"${CMAKE_COMMAND}\" -E echo ok)\n",
    )
    .unwrap();
    let r = Resolved::new(&dir, &CmakeSettings::default(), &[]);
    cmake::write_queries(&r.build_path).unwrap();
    let status = Command::new("sh")
        .arg("-c")
        .arg(r.configure_command(Shell::Posix))
        .current_dir(&dir)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap();
    assert!(status.success());
    let reply = cmake::load_reply(&r.build_path, None).unwrap();
    let hello = reply.target("hello").expect("the custom target is listed");
    assert_eq!(hello.kind, TargetKind::Utility);
    assert_eq!(reply.cache_value("CMAKE_BUILD_TYPE"), Some("Debug"));
    assert_eq!(cmake::list_tests(&r.build_path), ["smoke"]);
    let _ = std::fs::remove_dir_all(&dir);
}

//! Unit tests for the CMake module.

use super::*;
use proptest::prelude::*;

const PRESETS: &str = r#"{
  "version": 6,
  "configurePresets": [
    { "name": "base", "hidden": true, "generator": "Ninja",
      "binaryDir": "${sourceDir}/out/${presetName}",
      "cacheVariables": { "CMAKE_BUILD_TYPE": "Debug", "X": { "type": "BOOL", "value": true } } },
    { "name": "dev", "displayName": "Developer", "inherits": "base" },
    { "name": "rel", "inherits": ["base"],
      "cacheVariables": { "CMAKE_BUILD_TYPE": { "type": "STRING", "value": "Release" } } }
  ]
}"#;

const USER: &str = r#"{ "version": 6, "configurePresets": [
  { "name": "mine", "inherits": "dev", "binaryDir": "/tmp/mine" } ] }"#;

#[test]
fn presets_resolve_inherits_and_macros_and_hide_parents() {
    let root = Path::new("/src/proj");
    let p = presets_from(Some(PRESETS), Some(USER), root).unwrap();
    let names: Vec<_> = p.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["dev", "rel", "mine"]);
    assert_eq!(p[0].binary_dir.as_deref(), Some("/src/proj/out/dev"));
    assert_eq!(p[0].build_type.as_deref(), Some("Debug"));
    assert_eq!(p[0].generator.as_deref(), Some("Ninja"));
    assert_eq!(p[0].label(), "dev  -  Developer");
    assert_eq!(p[1].build_type.as_deref(), Some("Release"));
    assert_eq!(p[1].label(), "rel");
    assert_eq!(p[2].binary_dir.as_deref(), Some("/tmp/mine"));
    assert!(p[2].user);
    assert_eq!(p[2].build_type.as_deref(), Some("Debug"));
}

#[test]
fn preset_errors_are_typed() {
    let root = Path::new("/r");
    assert!(matches!(
        presets_from(Some("{"), None, root),
        Err(CmakeError::Presets { .. })
    ));
    let missing = r#"{"configurePresets":[{"name":"a","inherits":"nope"}]}"#;
    assert!(matches!(
        presets_from(Some(missing), None, root),
        Err(CmakeError::Inherits(n)) if n == "a"
    ));
    let looped =
        r#"{"configurePresets":[{"name":"a","inherits":"b"},{"name":"b","inherits":"a"}]}"#;
    assert!(matches!(
        presets_from(Some(looped), None, root),
        Err(CmakeError::Inherits(_))
    ));
    assert_eq!(presets_from(Some("{}"), None, root).unwrap(), []);
    assert_eq!(presets_from(None, None, root).unwrap(), []);
}

#[test]
fn macros_expand() {
    let s = expand_macros(
        "${sourceParentDir}/${sourceDirName}-${generator}${dollar}",
        Path::new("/a/b"),
        "p",
        "Ninja",
    );
    assert_eq!(s, "/a/b-Ninja$");
}

#[test]
fn settings_round_trip_and_keep_other_keys() {
    let text = "compile = \"make\"\n";
    let mut s = CmakeSettings::from_project_toml(text);
    assert_eq!(s, CmakeSettings::default());
    s.preset = Some("dev".into());
    s.set_build_target("app");
    s.set_launch_target("app");
    s.launch.insert(
        "app".into(),
        LaunchSettings {
            args: vec!["--x".into()],
            cwd: Some("data".into()),
            env: BTreeMap::from([("K".into(), "V".into())]),
        },
    );
    let out = s.store_in_project_toml(text).unwrap();
    assert!(out.contains("compile = \"make\""), "{out}");
    let back = CmakeSettings::from_project_toml(&out);
    assert_eq!(back, s);
    assert_eq!(back.choice().build.as_deref(), Some("app"));
    assert_eq!(back.launch_settings("app").args, ["--x"]);
    // "all" clears the build target.
    let mut s = back;
    s.set_build_target(ALL_TARGET);
    assert_eq!(s.choice().build, None);
    assert_eq!(s.choice().launch.as_deref(), Some("app"));
    // Choices are per preset.
    s.preset = None;
    assert_eq!(s.preset_key(), NO_PRESET_KEY);
    assert_eq!(s.choice(), TargetChoice::default());
}

#[test]
fn a_broken_project_file_is_not_overwritten() {
    let s = CmakeSettings::default();
    assert!(matches!(
        s.store_in_project_toml("not = [valid"),
        Err(CmakeError::ProjectFile(_))
    ));
    // Empty settings remove the table.
    let out = s
        .store_in_project_toml("[cmake]\npreset = \"x\"\n")
        .unwrap();
    assert!(!out.contains("cmake"), "{out}");
}

const CODEMODEL: &str = r#"{"kind":"codemodel","configurations":[
  {"name":"Debug","targets":[
    {"name":"app","jsonFile":"target-app.json"},
    {"name":"core","jsonFile":"target-core.json"}]},
  {"name":"Release","targets":[{"name":"app","jsonFile":"target-app-rel.json"}]}]}"#;

#[test]
fn codemodel_picks_the_configuration() {
    let (configs, targets) = parse_codemodel(CODEMODEL, None).unwrap();
    assert_eq!(configs, ["Debug", "Release"]);
    assert_eq!(targets.len(), 2);
    let (_, targets) = parse_codemodel(CODEMODEL, Some("Release")).unwrap();
    assert_eq!(
        targets,
        [("app".to_string(), "target-app-rel.json".to_string())]
    );
    let (_, targets) = parse_codemodel(CODEMODEL, Some("Nope")).unwrap();
    assert_eq!(
        targets.len(),
        2,
        "an unknown configuration falls back to the first"
    );
    assert!(parse_codemodel("[]", None).is_err());
}

#[test]
fn target_and_cache_parse() {
    let t = parse_target(
        r#"{"name":"app","type":"EXECUTABLE","artifacts":[{"path":"bin/app"}],
            "sources":[{"path":"src/main.cpp"},{"path":"src/util.cpp"}]}"#,
        Path::new("/b"),
    )
    .unwrap();
    assert_eq!(t.kind, TargetKind::Executable);
    assert_eq!(t.program(), Some(Path::new("/b/bin/app")));
    assert_eq!(t.sources, ["src/main.cpp", "src/util.cpp"]);
    assert_eq!(t.label(), "app  (executable)");
    assert!(parse_target("{}", Path::new("/b")).is_err());
    let c =
        parse_cache(r#"{"entries":[{"name":"CMAKE_BUILD_TYPE","value":"Debug","type":"STRING"}]}"#)
            .unwrap();
    assert_eq!(c[0].value, "Debug");
    assert_eq!(TargetKind::from_api("UTILITY").label(), "utility");
    assert_eq!(TargetKind::from_api("SHARED_LIBRARY").label(), "library");
    assert!(!TargetKind::from_api("INTERFACE_LIBRARY").buildable());
    assert_eq!(TargetKind::from_api("??"), TargetKind::Other);
}

#[test]
fn reply_choices() {
    let mk = |name: &str, kind| Target {
        name: name.into(),
        kind,
        sources: vec![],
        artifacts: vec![],
    };
    let reply = Reply {
        configurations: vec![],
        targets: vec![
            mk("zeta", TargetKind::Executable),
            mk("core", TargetKind::StaticLibrary),
            mk("iface", TargetKind::InterfaceLibrary),
            mk("alpha", TargetKind::Executable),
            mk("docs", TargetKind::Utility),
        ],
        cache: vec![],
    };
    assert_eq!(
        reply.build_choices(),
        ["all", "alpha", "core", "docs", "zeta"]
    );
    let launch: Vec<_> = reply
        .launch_choices()
        .iter()
        .map(|t| t.name.as_str())
        .collect();
    assert_eq!(launch, ["alpha", "zeta"]);
    assert!(reply.target("core").is_some());
    assert_eq!(reply.cache_value("X"), None);
}

#[test]
fn ctest_files_parse() {
    let f = parse_ctest_file(
        "add_test([=[smoke]=] \"/b/app\" \"--self-test\")\n\
         add_test(unit \"/b/unit\")\n\
         add_test( [==[Suite.Name]==] /b/t)\n\
         add_test(\"quoted \\\"one\\\"\" x)\n\
         add_test(foo_NOT_BUILT foo_NOT_BUILT)\n\
         subdirs(\"tests\" lib)\n\
         include(\"/b/x[1]_include.cmake\")\n",
    );
    assert_eq!(f.tests, ["smoke", "unit", "Suite.Name", "quoted \"one\""]);
    assert_eq!(f.subdirs, ["tests", "lib"]);
    assert_eq!(f.includes, ["/b/x[1]_include.cmake"]);
}

#[test]
fn test_at_point_finds_cases() {
    let src = [
        "#include <gtest/gtest.h>",
        "TEST(Math, Adds) {",
        "  EXPECT_EQ(1 + 1, 2);",
        "}",
        "TEST_CASE(\"vectors grow\", \"[vec]\") {",
        "  REQUIRE(true);",
        "}",
        "SCENARIO(\"a user logs in\") {}",
        "BOOST_AUTO_TEST_CASE(boost_case)",
        "TEST_CASE_METHOD(Fixture, \"with fixture\") {}",
    ];
    assert_eq!(test_name_at(&src, 0), None);
    let g = test_name_at(&src, 2).unwrap();
    assert_eq!(g.name, "Math.Adds");
    assert_eq!(g.regex, "Math\\.Adds(/[0-9]+)?$");
    let c = test_name_at(&src, 5).unwrap();
    assert_eq!(c.name, "vectors grow");
    assert_eq!(c.regex, "^vectors grow$");
    assert_eq!(
        test_name_at(&src, 7).unwrap().name,
        "Scenario: a user logs in"
    );
    assert_eq!(test_name_at(&src, 8).unwrap().name, "boost_case");
    assert_eq!(test_name_at(&src, 9).unwrap().name, "with fixture");
    assert!(knows_tests_in("CPP"));
    assert!(!knows_tests_in("rs"));
    assert_eq!(Resolved::exact_test_regex("a.b(c)"), "^a\\.b\\(c\\)$");
}

fn presets() -> Vec<ConfigurePreset> {
    presets_from(Some(PRESETS), None, Path::new("/w")).unwrap()
}

#[test]
fn commands_without_a_preset() {
    let root = Path::new("/w");
    let r = Resolved::new(root, &CmakeSettings::default(), &[]);
    assert_eq!(r.build_dir, "build");
    assert_eq!(r.build_path, Path::new("/w/build"));
    let sh = Shell::Posix;
    assert_eq!(
        r.configure_command(sh),
        "cmake -S . -B build -DCMAKE_BUILD_TYPE=Debug -DCMAKE_EXPORT_COMPILE_COMMANDS=ON"
    );
    assert_eq!(r.build_command(None, sh), "cmake --build build -j");
    assert_eq!(r.build_command(Some("all"), sh), "cmake --build build -j");
    assert_eq!(r.clean_command(sh), "cmake --build build --target clean");
    assert_eq!(r.install_command(sh), "cmake --install build");
    assert_eq!(
        r.test_command(None, sh),
        "ctest --test-dir build --output-on-failure"
    );
    assert_eq!(
        r.test_command(Some("^a b$"), sh),
        "ctest --test-dir build --output-on-failure -R '^a b$'"
    );
    assert_eq!(
        r.package_command(sh),
        "cpack --config build/CPackConfig.cmake"
    );
    let life = r.lifecycle(None, root, sh);
    assert_eq!(life.run, None, "no launch target, no run command");
    assert_eq!(life.compile.as_deref(), Some("cmake --build build -j"));
}

#[test]
fn commands_with_a_preset_type_targets_and_jobs() {
    let root = Path::new("/w");
    let mut s = CmakeSettings {
        preset: Some("dev".into()),
        build_type: Some("RelWithDebInfo".into()),
        jobs: Some(4),
        ..CmakeSettings::default()
    };
    s.set_build_target("core");
    s.set_launch_target("app");
    let r = Resolved::new(root, &s, &presets());
    assert_eq!(r.build_dir, "out/dev");
    let sh = Shell::Posix;
    assert_eq!(
        r.configure_command(sh),
        "cmake --preset dev -DCMAKE_BUILD_TYPE=RelWithDebInfo -DCMAKE_EXPORT_COMPILE_COMMANDS=ON"
    );
    assert_eq!(
        r.build_command(r.build_target.as_deref(), sh),
        "cmake --build out/dev --config RelWithDebInfo --target core -j 4"
    );
    let launch = LaunchSettings {
        args: vec!["a b".into()],
        cwd: Some("data".into()),
        env: BTreeMap::from([("K".into(), "v 1".into())]),
    };
    // The expected lines spell paths with `/`, as `Path::join` does on Unix.
    if cfg!(unix) {
        let run = r.run_command("app", Path::new("/w/out/dev/app"), &launch, root, sh);
        assert_eq!(
            run,
            "cmake --build out/dev --config RelWithDebInfo --target app -j 4 && \
             cd /w/data && env 'K=v 1' /w/out/dev/app 'a b'"
        );
        let cmd = r.run_command("app", Path::new("C:/b/app.exe"), &launch, root, Shell::Cmd);
        assert!(
            cmd.contains("cd /d /w/data && set \"K=v 1\" && C:/b/app.exe \"a b\""),
            "{cmd}"
        );
        let life = r.lifecycle(Some((Path::new("/w/out/dev/app"), &launch)), root, sh);
        assert_eq!(life.run.as_deref(), Some(run.as_str()));
    }
    // A preset without binaryDir passes -B; a vanished preset is no preset.
    let no_dir = presets_from(Some(r#"{"configurePresets":[{"name":"p"}]}"#), None, root).unwrap();
    let s = CmakeSettings {
        preset: Some("p".into()),
        ..CmakeSettings::default()
    };
    let r = Resolved::new(root, &s, &no_dir);
    assert_eq!(
        r.configure_command(sh),
        "cmake --preset p -B build -DCMAKE_EXPORT_COMPILE_COMMANDS=ON"
    );
    let r = Resolved::new(root, &s, &[]);
    assert!(r.preset.is_none());
    assert!(r.configure_command(sh).starts_with("cmake -S . -B build"));
}

#[test]
fn launch_cwd_and_clangd() {
    let root = Path::new("/w");
    assert_eq!(launch_cwd(&LaunchSettings::default(), root), root);
    let l = LaunchSettings {
        cwd: Some("/abs".into()),
        ..LaunchSettings::default()
    };
    assert_eq!(launch_cwd(&l, root), Path::new("/abs"));
    assert_eq!(
        clangd_args(Path::new("/w/build")),
        ["--compile-commands-dir=/w/build"]
    );
}

#[test]
fn file_api_paths() {
    use std::error::Error as _;
    let b = Path::new("/b");
    assert_eq!(query_dir(b), Path::new("/b/.cmake/api/v1/query"));
    assert_eq!(reply_dir(b), Path::new("/b/.cmake/api/v1/reply"));
    assert!(matches!(
        load_reply(Path::new("/definitely/not/here"), None),
        Err(CmakeError::NoReply)
    ));
    assert_eq!(
        list_tests(Path::new("/definitely/not/here")),
        Vec::<String>::new()
    );
    assert!(CmakeError::NoReply.to_string().contains("configure"));

    // Invalid presets JSON shapes + MODULE/OBJECT/Other TargetKind parsing & labels.
    assert!(presets_from(Some("[]"), None, Path::new("/r")).is_err());
    assert!(presets_from(Some(r#"{"configurePresets": 1}"#), None, Path::new("/r")).is_err());
    assert!(presets_from(Some(r#"{"configurePresets": [{}]}"#), None, Path::new("/r")).is_err());
    let mod_t = parse_target(r#"{"name":"m","type":"MODULE_LIBRARY"}"#, Path::new("/b")).unwrap();
    assert_eq!(mod_t.kind, TargetKind::ModuleLibrary);
    let obj_t = parse_target(r#"{"name":"o","type":"OBJECT_LIBRARY"}"#, Path::new("/b")).unwrap();
    assert_eq!(obj_t.kind, TargetKind::ObjectLibrary);
    assert_eq!(TargetKind::Other.label(), "other");

    let io_err: CmakeError = std::io::Error::other("disk").into();
    assert!(std::error::Error::source(&io_err).is_some());
    assert!(io_err.to_string().contains("disk"));
    for e in [
        CmakeError::Presets {
            file: "CMakePresets.json".into(),
            message: "bad".into(),
        },
        CmakeError::Inherits("base".into()),
        CmakeError::ProjectFile("toml".into()),
        CmakeError::NoReply,
        CmakeError::Reply("index".into()),
    ] {
        assert_ne!(e.to_string(), "");
        assert!(e.source().is_none());
    }

    // `read_reply` rejects reply filenames escaping the reply directory and missing files.
    let dir = std::env::temp_dir().join(format!("vix-cmake-e-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let reply_dir = dir.join(".cmake/api/v1/reply");
    std::fs::create_dir_all(&reply_dir).unwrap();
    std::fs::write(
        reply_dir.join("index-1.json"),
        r#"{"objects":[{"kind":"codemodel","version":{"major":2},"jsonFile":"../escape.json"}]}"#,
    )
    .unwrap();
    assert!(matches!(load_reply(&dir, None), Err(CmakeError::Reply(_))));
    std::fs::write(
        reply_dir.join("index-1.json"),
        r#"{"objects":[{"kind":"codemodel","version":{"major":2},"jsonFile":"missing.json"}]}"#,
    )
    .unwrap();
    assert!(matches!(load_reply(&dir, None), Err(CmakeError::Reply(_))));

    // `list_tests` follows relative and absolute `include(...)` files.
    let abs_inc = dir.join("abs_extra.cmake");
    std::fs::write(&abs_inc, "add_test(abs_t ./a)\n").unwrap();
    std::fs::write(dir.join("rel_extra.cmake"), "add_test(rel_t ./r)\n").unwrap();
    std::fs::write(
        dir.join("CTestTestfile.cmake"),
        format!(
            "include(\"rel_extra.cmake\")\ninclude(\"{}\")\n",
            // CMake paths use `/`; a Windows `\` would read as an escape.
            abs_inc.display().to_string().replace('\\', "/")
        ),
    )
    .unwrap();
    let tests = list_tests(&dir);
    assert!(tests.contains(&"rel_t".to_string()));
    assert!(tests.contains(&"abs_t".to_string()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cmake_edge_branches_for_presets_replies_and_ctest() {
    // Non-string/bool/object cache variable is ignored; child generator overrides parent.
    let presets_json = r#"{
        "configurePresets": [
            {"name": "base", "generator": "Unix Makefiles", "binaryDir": "b"},
            {
                "name": "child",
                "inherits": "base",
                "generator": "Ninja",
                "cacheVariables": {"NUM": 42, "CMAKE_BUILD_TYPE": "Debug"}
            }
        ]
    }"#;
    let presets = presets_from(Some(presets_json), None, Path::new("/proj")).unwrap();
    let child = presets.iter().find(|p| p.name == "child").unwrap();
    assert_eq!(child.generator.as_deref(), Some("Ninja"));
    assert_eq!(child.build_type.as_deref(), Some("Debug"));

    // `parse_index` when `objects` is not an array.
    assert_eq!(parse_index(r#"{"objects": "bad"}"#).unwrap(), (None, None));

    // `parse_target` preserves absolute artifact paths.
    let target = parse_target(
        r#"{"name":"app","type":"EXECUTABLE","artifacts":[{"path":"/abs/app"}]}"#,
        Path::new("/proj/build"),
    )
    .unwrap();
    assert_eq!(target.artifacts, vec![PathBuf::from("/abs/app")]);

    // `parse_ctest_file` ignores unterminated quoted argument.
    let ctest = parse_ctest_file("add_test(\"unterminated ./a)\n");
    assert_eq!(ctest.tests, Vec::<String>::new());

    // `display_relative` falls back to full path when outside root.
    assert_eq!(
        display_relative(Path::new("/elsewhere/build"), Path::new("/proj")),
        "/elsewhere/build"
    );

    // `load_reply` with no codemodel object and `list_tests` with self-include + duplicate test.
    let dir = std::env::temp_dir().join(format!("vix-cmake-edge-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let reply_dir = dir.join(".cmake/api/v1/reply");
    std::fs::create_dir_all(&reply_dir).unwrap();
    std::fs::write(reply_dir.join("index-1.json"), r#"{"objects":[]}"#).unwrap();
    let empty_reply = load_reply(&dir, None).unwrap();
    assert_eq!(empty_reply.targets, Vec::new());

    std::fs::write(
        dir.join("CTestTestfile.cmake"),
        "add_test(dup ./a)\nadd_test(dup ./a)\ninclude(\"CTestTestfile.cmake\")\n",
    )
    .unwrap();
    assert_eq!(list_tests(&dir), vec!["dup".to_string()]);
    let _ = std::fs::remove_dir_all(&dir);
}

proptest! {
    #[test]
    fn parsers_never_panic(text in ".{0,200}") {
        let _ = presets_from(Some(&text), Some(&text), Path::new("/r"));
        let _ = parse_index(&text);
        let _ = parse_codemodel(&text, Some("Debug"));
        let _ = parse_target(&text, Path::new("/b"));
        let _ = parse_cache(&text);
        let _ = parse_ctest_file(&text);
        let lines: Vec<&str> = text.lines().collect();
        let _ = test_name_at(&lines, 3);
    }
}

//! **Project → Subproject** in a sparse checkout (T800c,
//! `spec/git-monorepos`): the nearest subproject is found by walking up
//! from the active file through the working tree, so a manifest outside the
//! checkout's cone is not there to find and one inside it always is.

use super::common::*;

/// A repository with a root workspace and two subprojects, `services/p20`
/// and `services/p21`, committed and then narrowed to a sparse checkout by
/// `sparse` (the arguments after `git sparse-checkout set`).
fn sparse_repo(tag: &str, sparse: &[&str]) -> PathBuf {
    let dir = unique_dir(tag);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let dir = dunce::canonicalize(&dir).unwrap();
    init_git_repo(&dir, "Sparse Test");
    fs::write(dir.join("Cargo.toml"), "[workspace]\n").unwrap();
    for p in ["p20", "p21"] {
        let src = dir.join(format!("services/{p}/src"));
        fs::create_dir_all(&src).unwrap();
        fs::write(
            dir.join(format!("services/{p}/Cargo.toml")),
            format!("[package]\nname=\"{p}\"\nversion=\"0.1.0\"\n"),
        )
        .unwrap();
        fs::write(src.join("main.rs"), "fn main() {}\n").unwrap();
    }
    fixture_git(&dir, &["add", "-A"]);
    fixture_git(&dir, &["commit", "-q", "-m", "fixture"]);
    let mut args = vec!["sparse-checkout", "set"];
    args.extend_from_slice(sparse);
    fixture_git(&dir, &args);
    dir
}

#[test]
fn subproject_in_a_cone_sparse_checkout() {
    let dir = sparse_repo("t800c-cone", &["--cone", "services/p20"]);
    assert!(
        !dir.join("services/p21").exists(),
        "p21 is outside the cone"
    );
    let mut app = App::new(dir.clone(), Settings::default());
    app.open_initial(&dir.join("services/p20/src/main.rs"));
    app.run_action("project.subproject.find_file");
    assert_eq!(
        app.palette_file_scope(),
        Some("services/p20"),
        "status: {}",
        app.status
    );
    let _ = fs::remove_dir_all(&dir);
}

/// A manifest the sparse checkout leaves out is not in the working tree, so
/// the file it would have covered has no subproject (decision recorded in
/// the tasks spec).
#[test]
fn manifest_outside_a_sparse_checkout_is_not_found() {
    let dir = sparse_repo(
        "t800c-no-cone",
        &["--no-cone", "/*", "!/services/p21/Cargo.toml"],
    );
    assert!(dir.join("services/p21/src/main.rs").exists());
    assert!(!dir.join("services/p21/Cargo.toml").exists());
    let mut app = App::new(dir.clone(), Settings::default());
    app.open_initial(&dir.join("services/p21/src/main.rs"));
    app.run_action("project.subproject.find_file");
    assert_eq!(app.palette_file_scope(), None);
    assert!(app.palette.is_none());
    assert!(
        !app.status.is_empty(),
        "the action says there is no subproject"
    );
    let _ = fs::remove_dir_all(&dir);
}

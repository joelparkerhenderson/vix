//! Monorepo subproject discovery: the nearest enclosing project-type marker
//! file for any given path.

use crate::project_type::PROJECT_TYPES;

/// One subproject: a project-relative directory containing at least one
/// registered [`ProjectType`](crate::project_type::ProjectType) marker
/// file. The project root itself is never a `Subproject` — only
/// directories *below* it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Subproject {
    /// The subproject's root, relative to the overall project root, using
    /// `/` as the separator regardless of host OS (e.g.
    /// `"crates/vix-org"`). Never empty.
    pub relative_root: String,
}

/// Split a `/`-separated relative path into `(directory, file name)`; the
/// directory is `""` for a file at the root.
fn split_dir_file(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

/// Scan a project's own file listing (already gitignore-aware — the host
/// supplies relative-path strings, e.g. from its own file index) for any
/// marker file belonging to a registered
/// [`ProjectType`](crate::project_type::ProjectType), at any directory below
/// the project root. Returns one [`Subproject`] per directory containing at
/// least one marker, deduplicated and sorted by `relative_root` for
/// deterministic output. A marker file directly at the project root (no `/`
/// in its path) does **not** produce a `Subproject` — the project root
/// itself is not a subproject of itself.
#[must_use]
pub fn find_subprojects(project_relative_files: &[&str]) -> Vec<Subproject> {
    let marker_names: Vec<&str> = PROJECT_TYPES
        .iter()
        .flat_map(|t| t.marker_files.iter().copied())
        .collect();

    // Marker files per directory, in first-seen order.
    let mut found: Vec<(String, Vec<&str>)> = Vec::new();
    for path in project_relative_files {
        let (dir, file) = split_dir_file(path);
        if dir.is_empty() || !marker_names.contains(&file) {
            continue;
        }
        match found.iter_mut().find(|(d, _)| d == dir) {
            Some((_, files)) => files.push(file),
            None => found.push((dir.to_string(), vec![file])),
        }
    }
    // A directory whose only marker is `CMakeLists.txt` below another CMake
    // directory (or a CMake root) is an `add_subdirectory` of that project,
    // not a project of its own.
    let root_is_cmake = project_relative_files.contains(&crate::cmake::MARKER);
    let cmake_dirs: Vec<String> = found
        .iter()
        .filter(|(_, files)| files.contains(&crate::cmake::MARKER))
        .map(|(d, _)| format!("{d}/"))
        .collect();
    let mut dirs: Vec<String> = found
        .iter()
        .filter(|(dir, files)| {
            let only_cmake = files.iter().all(|f| *f == crate::cmake::MARKER);
            let nested = root_is_cmake || cmake_dirs.iter().any(|a| dir.starts_with(a.as_str()));
            !(only_cmake && nested)
        })
        .map(|(d, _)| d.clone())
        .collect();
    dirs.sort();
    dirs.into_iter()
        .map(|relative_root| Subproject { relative_root })
        .collect()
}

/// The nearest enclosing subproject for a given project-relative file path
/// (longest matching `relative_root` prefix), or `None` if no subproject
/// contains it — commands should then run at the project root, or the host
/// should report that no manifest was found: if there's no manifest between
/// the current file and the project root, those commands should say so
/// rather than silently building the whole repository.
#[must_use]
pub fn nearest_subproject<'a>(
    subprojects: &'a [Subproject],
    project_relative_file: &str,
) -> Option<&'a Subproject> {
    subprojects
        .iter()
        .filter(|s| {
            project_relative_file == s.relative_root
                || project_relative_file.starts_with(&format!("{}/", s.relative_root))
        })
        .max_by_key(|s| s.relative_root.len())
}

/// Every marker file that could make a directory enclosing
/// `project_relative_file` a subproject (T800c): each registered marker
/// name in the file's own directory, then in each parent up to and including
/// the project root, as `/`-separated project-relative paths. A host checks
/// which of them exist (a few `stat`s through its file-system authority,
/// one batch on a remote machine) and passes those to
/// [`nearest_subproject_from_markers`], so finding the active file's
/// subproject needs no listing of the whole project. The root's own markers
/// are included because a CMake root decides whether a `CMakeLists.txt`
/// below it is a project of its own.
#[must_use]
pub fn marker_paths_above(project_relative_file: &str) -> Vec<String> {
    let marker_names: Vec<&str> = PROJECT_TYPES
        .iter()
        .flat_map(|t| t.marker_files.iter().copied())
        .collect();
    let mut out = Vec::new();
    let mut dir = split_dir_file(project_relative_file.trim_matches('/')).0;
    loop {
        for name in &marker_names {
            let path = if dir.is_empty() {
                (*name).to_string()
            } else {
                format!("{dir}/{name}")
            };
            if !out.contains(&path) {
                out.push(path);
            }
        }
        if dir.is_empty() {
            break;
        }
        dir = split_dir_file(dir).0;
    }
    out
}

/// The nearest subproject enclosing `project_relative_file`, given which of
/// [`marker_paths_above`]'s paths exist (`present_markers`, in any order).
/// The same rules as [`find_subprojects`] apply — the project root is never
/// a subproject, and a directory whose only marker is `CMakeLists.txt` below
/// a CMake root or another CMake directory is not one — so the answer is
/// the one [`nearest_subproject`] gives over a complete file listing.
#[must_use]
pub fn nearest_subproject_from_markers(
    project_relative_file: &str,
    present_markers: &[&str],
) -> Option<Subproject> {
    let subprojects = find_subprojects(present_markers);
    nearest_subproject(&subprojects, project_relative_file.trim_matches('/')).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn finds_subprojects_from_marker_files() {
        let files = [
            "Cargo.toml",
            "crates/vix-org/Cargo.toml",
            "crates/vix-org/src/lib.rs",
            "crates/vix-tasks/Cargo.toml",
            "web/package.json",
        ];
        let subs = find_subprojects(&files);
        let roots: Vec<_> = subs.iter().map(|s| s.relative_root.as_str()).collect();
        assert_eq!(roots, ["crates/vix-org", "crates/vix-tasks", "web"]);
    }

    #[test]
    fn nested_cmake_directories_are_not_subprojects() {
        let files = [
            "CMakeLists.txt",
            "src/CMakeLists.txt",
            "tools/gen/Cargo.toml",
            "tools/gen/CMakeLists.txt",
        ];
        let roots: Vec<_> = find_subprojects(&files)
            .into_iter()
            .map(|s| s.relative_root)
            .collect();
        assert_eq!(roots, ["tools/gen"]);
        // Without a CMake root, the top CMake directory is a subproject and
        // the one below it is not.
        let files = ["native/CMakeLists.txt", "native/lib/CMakeLists.txt"];
        let roots: Vec<_> = find_subprojects(&files)
            .into_iter()
            .map(|s| s.relative_root)
            .collect();
        assert_eq!(roots, ["native"]);
    }

    #[test]
    fn project_root_marker_is_not_a_subproject() {
        let files = ["Cargo.toml", "package.json"];
        assert_eq!(find_subprojects(&files), []);
    }

    #[test]
    fn deduplicates_multiple_markers_in_same_dir() {
        let files = ["web/package.json", "web/yarn.lock"];
        let subs = find_subprojects(&files);
        assert_eq!(subs.len(), 1);
        assert_eq!(subs[0].relative_root, "web");
    }

    #[test]
    fn nested_monorepo_picks_longest_prefix() {
        let subs = vec![
            Subproject {
                relative_root: "packages".into(),
            },
            Subproject {
                relative_root: "packages/core".into(),
            },
        ];
        let nearest = nearest_subproject(&subs, "packages/core/src/index.ts");
        assert_eq!(nearest.unwrap().relative_root, "packages/core");
    }

    #[test]
    fn no_enclosing_subproject_is_none() {
        let subs = vec![Subproject {
            relative_root: "crates/vix-org".into(),
        }];
        assert!(nearest_subproject(&subs, "src/main.rs").is_none());
    }

    #[test]
    fn file_exactly_at_subproject_root_matches() {
        let subs = vec![Subproject {
            relative_root: "crates/vix-org".into(),
        }];
        let nearest = nearest_subproject(&subs, "crates/vix-org/Cargo.toml");
        assert!(nearest.is_some());
    }

    /// Which of `marker_paths_above(file)` exist in `files`.
    fn present<'a>(file: &str, files: &[&'a str]) -> Vec<&'a str> {
        let wanted = marker_paths_above(file);
        files
            .iter()
            .copied()
            .filter(|f| wanted.iter().any(|w| w == f))
            .collect()
    }

    #[test]
    fn marker_paths_cover_every_ancestor_and_the_root() {
        let paths = marker_paths_above("services/p20/src/main.rs");
        for want in [
            "services/p20/src/Cargo.toml",
            "services/p20/Cargo.toml",
            "services/Cargo.toml",
            "Cargo.toml",
            "services/p20/package.json",
            "CMakeLists.txt",
        ] {
            assert!(paths.iter().any(|p| p == want), "{want} missing: {paths:?}");
        }
        // Each name once per directory, even when two project types share it.
        let count = paths
            .iter()
            .filter(|p| *p == "services/p20/package.json")
            .count();
        assert_eq!(count, 1);
        assert!(
            !paths
                .iter()
                .any(|p| p.starts_with("services/p20/src/main.rs/"))
        );
        // A file at the root asks only about the root.
        assert!(
            marker_paths_above("README.md")
                .iter()
                .all(|p| !p.contains('/'))
        );
    }

    #[test]
    fn markers_find_the_nearest_and_nested_subproject() {
        let files = [
            "Cargo.toml",
            "packages/package.json",
            "packages/core/package.json",
            "packages/core/src/index.ts",
        ];
        let file = "packages/core/src/index.ts";
        let found = nearest_subproject_from_markers(file, &present(file, &files));
        assert_eq!(found.unwrap().relative_root, "packages/core");
        let file = "packages/README.md";
        let found = nearest_subproject_from_markers(file, &present(file, &files));
        assert_eq!(found.unwrap().relative_root, "packages");
        // A manifest only at the root: no subproject.
        assert!(nearest_subproject_from_markers("src/main.rs", &["Cargo.toml"]).is_none());
    }

    #[test]
    fn markers_follow_the_cmake_nesting_rule() {
        let files = ["CMakeLists.txt", "src/CMakeLists.txt", "src/a.c"];
        assert!(nearest_subproject_from_markers("src/a.c", &present("src/a.c", &files)).is_none());
        let files = ["native/CMakeLists.txt", "native/lib/CMakeLists.txt"];
        let file = "native/lib/x.c";
        let found = nearest_subproject_from_markers(file, &present(file, &files));
        assert_eq!(found.unwrap().relative_root, "native");
    }

    proptest! {
        /// The marker walk answers as the full listing does.
        #[test]
        fn markers_agree_with_the_full_listing(
            paths in proptest::collection::vec("(a|b|c)(/(a|b|c)){0,3}/(Cargo.toml|CMakeLists.txt|x.rs)", 1..12),
            pick in 0usize..12,
        ) {
            let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
            let file = refs[pick % refs.len()];
            let all = find_subprojects(&refs);
            let want = nearest_subproject(&all, file).cloned();
            prop_assert_eq!(nearest_subproject_from_markers(file, &present(file, &refs)), want);
        }

        #[test]
        fn find_subprojects_never_panics(paths in proptest::collection::vec("[a-zA-Z0-9/._-]{0,20}", 0..10)) {
            let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
            let _ = find_subprojects(&refs);
        }
    }
}

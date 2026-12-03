//! Path scopes (T800d): limit a status, a log or a grep to part of the
//! working tree, so a monorepo's one subproject costs what that subproject
//! costs rather than what the whole repository does.
//!
//! [`PathScope`] is pure (it builds the pathspec and tests a status row);
//! [`status_in`] and [`workspace_prefix`] run `git` and need the `process`
//! feature. Re-exported from the crate root. See `crates/vix-git/spec/index.md`,
//! "Path scopes".

#[cfg(feature = "process")]
use std::path::Path;

use crate::FileStatus;

/// Which part of the working tree a git command covers.
///
/// Status rows are compared as [`status`](crate::status) gives them:
/// relative to the workspace root, `/`-separated, with `../` for a path
/// outside it (T650).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum PathScope {
    /// The whole repository, wherever the workspace root sits in it (the
    /// default, as Vim's fugitive `:Git` shows).
    #[default]
    Repository,
    /// The workspace root's own directory and below (`-- .`): the same as
    /// [`PathScope::Repository`] when the root is the top level, smaller when
    /// the workspace was opened at a subdirectory of the repository.
    Workspace,
    /// One directory below the workspace root, relative to it and
    /// `/`-separated (a subproject's `relative_root`). An empty directory
    /// means the root itself, as [`PathScope::Workspace`].
    Dir(String),
}

impl PathScope {
    /// A directory scope, its separators normalized to `/` and any leading
    /// `./` or trailing `/` dropped.
    #[must_use]
    pub fn dir(rel: &str) -> Self {
        let rel = rel.replace('\\', "/");
        let mut rel = rel.as_str();
        while let Some(rest) = rel.strip_prefix("./") {
            rel = rest;
        }
        PathScope::Dir(rel.trim_end_matches('/').to_string())
    }

    /// The pathspec to put after `--` (relative to the workspace root, where
    /// Vix runs git), or `None` for the whole repository. A directory that
    /// starts with `:` gets a `./` in front, so git never reads it as pathspec
    /// magic.
    #[must_use]
    pub fn pathspec(&self) -> Option<String> {
        match self {
            PathScope::Repository => None,
            PathScope::Workspace => Some(".".to_string()),
            PathScope::Dir(d) if d.is_empty() => Some(".".to_string()),
            PathScope::Dir(d) if d.starts_with(':') => Some(format!("./{d}")),
            PathScope::Dir(d) => Some(d.clone()),
        }
    }

    /// Whether the status row path `rel` (workspace-root-relative, `../`
    /// outside the root) lies inside this scope.
    #[must_use]
    pub fn contains(&self, rel: &str) -> bool {
        let outside_root = rel == ".." || rel.starts_with("../");
        match self {
            PathScope::Repository => true,
            PathScope::Workspace => !outside_root,
            PathScope::Dir(d) if d.is_empty() => !outside_root,
            PathScope::Dir(d) => rel
                .strip_prefix(d.as_str())
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/')),
        }
    }
}

/// Replace the rows of `all` that lie inside `scope` with `fresh` (a status
/// run limited to that scope), keeping every row outside it. The fresh rows
/// take the place of the first row they replace, or go at the end when the
/// scope held none, so the rest of the list keeps its order.
pub fn merge_scoped_status(all: &mut Vec<FileStatus>, scope: &PathScope, fresh: Vec<FileStatus>) {
    if *scope == PathScope::Repository {
        *all = fresh;
        return;
    }
    let at = all.iter().position(|row| scope.contains(&row.path));
    let mut kept: Vec<FileStatus> = Vec::with_capacity(all.len());
    let mut fresh = Some(fresh);
    for (i, row) in std::mem::take(all).into_iter().enumerate() {
        if Some(i) == at
            && let Some(rows) = fresh.take()
        {
            kept.extend(rows);
        }
        if !scope.contains(&row.path) {
            kept.push(row);
        }
    }
    if let Some(rows) = fresh {
        kept.extend(rows);
    }
    *all = kept;
}

#[cfg(feature = "process")]
/// The changed files inside `scope`: `git status --porcelain -- <pathspec>`
/// run in `dir` (the workspace root), the paths made relative to `dir` as
/// [`status`](crate::status) makes them. On the T800 fixture one subproject's
/// status takes 23 ms where the whole repository's takes 359 ms.
#[must_use]
pub fn status_in(dir: &Path, scope: &PathScope) -> Vec<FileStatus> {
    let Some(spec) = scope.pathspec() else {
        return crate::status(dir);
    };
    crate::index_refresh::refresh_index_once(dir);
    let mut rows = crate::git_stdout(dir, &["status", "--porcelain", "--", &spec])
        .map_or_default(|s| crate::parse_status(&s));
    if let Some(loc) = crate::locate(dir).filter(|l| !l.prefix.is_empty()) {
        for row in &mut rows {
            row.path = crate::relative_to_prefix(&loc.prefix, &row.path);
        }
    }
    rows
}

#[cfg(feature = "process")]
/// Where `dir` sits below its repository's top level (`git rev-parse
/// --show-prefix`, such as `"services/p20/"`; empty at the top level), or
/// `None` outside a working tree. A non-empty answer is when
/// [`PathScope::Workspace`] is narrower than the whole repository.
#[must_use]
pub fn workspace_prefix(dir: &Path) -> Option<String> {
    crate::locate(dir).map(|l| l.prefix)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Change;

    fn row(path: &str) -> FileStatus {
        FileStatus {
            path: path.to_string(),
            staged: None,
            unstaged: Some(Change::Modified),
        }
    }

    #[test]
    fn dir_normalizes_separators_and_slashes() {
        assert_eq!(
            PathScope::dir("./services/p20/"),
            PathScope::Dir("services/p20".into())
        );
        assert_eq!(
            PathScope::dir("services\\p20"),
            PathScope::Dir("services/p20".into())
        );
        assert_eq!(PathScope::dir(""), PathScope::Dir(String::new()));
    }

    #[test]
    fn pathspec_names_the_scope() {
        assert_eq!(PathScope::Repository.pathspec(), None);
        assert_eq!(PathScope::Workspace.pathspec().as_deref(), Some("."));
        assert_eq!(PathScope::dir("").pathspec().as_deref(), Some("."));
        assert_eq!(
            PathScope::dir("services/p20").pathspec().as_deref(),
            Some("services/p20")
        );
        assert_eq!(
            PathScope::dir(":(glob)x").pathspec().as_deref(),
            Some("./:(glob)x")
        );
    }

    #[test]
    fn contains_matches_whole_path_components() {
        let s = PathScope::dir("services/p2");
        assert!(s.contains("services/p2"));
        assert!(s.contains("services/p2/src/main.rs"));
        assert!(
            !s.contains("services/p20/src/main.rs"),
            "p20 is not inside p2"
        );
        assert!(!s.contains("services"));
        assert!(!s.contains("../services/p2/x"));
        assert!(PathScope::Repository.contains("../other/x"));
        assert!(PathScope::Workspace.contains("src/x"));
        assert!(!PathScope::Workspace.contains("../other/x"));
        assert!(!PathScope::Workspace.contains(".."));
        assert!(
            PathScope::Workspace.contains("..hidden"),
            "a name, not a parent"
        );
        assert!(!PathScope::dir("").contains("../x"));
    }

    #[test]
    fn merge_replaces_only_the_rows_inside_the_scope() {
        let mut all = vec![row("a/x"), row("sub/old"), row("b/y"), row("sub/gone")];
        merge_scoped_status(&mut all, &PathScope::dir("sub"), vec![row("sub/new")]);
        let paths: Vec<&str> = all.iter().map(|r| r.path.as_str()).collect();
        assert_eq!(paths, ["a/x", "sub/new", "b/y"]);
    }

    #[test]
    fn merge_appends_when_the_scope_held_no_rows() {
        let mut all = vec![row("a/x")];
        merge_scoped_status(&mut all, &PathScope::dir("sub"), vec![row("sub/new")]);
        let paths: Vec<&str> = all.iter().map(|r| r.path.as_str()).collect();
        assert_eq!(paths, ["a/x", "sub/new"]);
        merge_scoped_status(&mut all, &PathScope::dir("sub"), Vec::new());
        assert_eq!(all, vec![row("a/x")], "a clean scope drops its rows");
    }

    #[test]
    fn merge_with_the_whole_repository_replaces_everything() {
        let mut all = vec![row("a/x"), row("../b")];
        merge_scoped_status(&mut all, &PathScope::Repository, vec![row("c")]);
        assert_eq!(all, vec![row("c")]);
        let mut all = vec![row("a/x"), row("../b")];
        merge_scoped_status(&mut all, &PathScope::Workspace, vec![row("a/z")]);
        assert_eq!(all, vec![row("a/z"), row("../b")]);
    }

    #[cfg(feature = "process")]
    #[test]
    fn status_in_repository_scope_delegates_to_whole_repo_status() {
        let dir = std::env::temp_dir().join(format!("vix-git-scope-all-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(status_in(&dir, &PathScope::Repository), Vec::new());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

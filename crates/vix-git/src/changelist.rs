//! Changelists (T941): named groups of changed files, as `IntelliJ` keeps
//! them, so one working tree can hold several unrelated changes and commit
//! or shelve each on its own.
//!
//! The model is pure: [`Changelists`] assigns workspace-relative paths to
//! named lists, and every path no list claims belongs to the default list
//! (the empty name, shown as "Changes"). It is not stored in git; the host
//! keeps it per workspace in its session. A list is **shelved** with
//! `git stash push --include-untracked -m <shelf message> -- <its files>`
//! ([`stash_push_paths`]) and **unshelved** by popping the most recent stash
//! carrying its name ([`find_shelf`]). It is **committed** by staging exactly
//! its files ([`stage_paths`]) once [`commit_blockers`] says no file of
//! another list is staged, so the commit cannot mix lists.
//!
//! Re-exported from the crate root; the runners need the `process` feature.
//! See `crates/vix-git/spec/git-panel/index.md`, "Changelists".

#[cfg(feature = "process")]
use std::path::Path;

#[cfg(feature = "process")]
use crate::GitError;
use crate::{FileStatus, StashEntry};

/// The longest changelist name accepted, in characters.
pub const MAX_CHANGELIST_NAME: usize = 100;

/// One changelist: its name (empty for the default list), the files
/// assigned to it, and the files shelved from it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Changelist {
    /// The list's name; the empty string is the default list.
    pub name: String,
    /// Workspace-relative paths assigned to the list. The default list
    /// holds none: it is every changed path no other list claims.
    pub files: Vec<String>,
    /// Workspace-relative paths stashed by the list's last shelve, put
    /// back into it when it is unshelved.
    pub shelved: Vec<String>,
}

impl Changelist {
    /// A list named `name` holding `files`, with `shelved` files on its
    /// shelf.
    #[must_use]
    pub fn new(name: impl Into<String>, files: Vec<String>, shelved: Vec<String>) -> Self {
        Changelist {
            name: name.into(),
            files,
            shelved,
        }
    }

    /// Whether this is the default list.
    #[must_use]
    pub fn is_default(&self) -> bool {
        self.name.is_empty()
    }
}

/// Why a changelist operation was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ChangelistError {
    /// The name is empty or only whitespace.
    EmptyName,
    /// The name is longer than [`MAX_CHANGELIST_NAME`] or holds a control
    /// character (it becomes a stash message).
    InvalidName,
    /// A list of that name already exists.
    Exists,
    /// No list has that name.
    Unknown,
    /// The default list cannot be removed.
    Default,
    /// The list still has shelved files; unshelve them first, or the shelf
    /// would lose its list.
    Shelved,
}

/// Every changelist of one workspace: the default list first, then the
/// named lists in the order they were made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Changelists {
    /// The default list first, then the named ones.
    lists: Vec<Changelist>,
}

impl Default for Changelists {
    fn default() -> Self {
        Changelists {
            lists: vec![Changelist::default()],
        }
    }
}

impl Changelists {
    /// Only the default list.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Rebuild from saved lists (the host's session records). The default
    /// list comes first whatever the order given, a list whose name is
    /// invalid or repeated is dropped, and a path claimed twice stays in the
    /// first list that claims it.
    #[must_use]
    pub fn from_lists(saved: Vec<Changelist>) -> Self {
        let mut out = Self::new();
        let mut seen: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        for list in saved {
            if list.is_default() {
                if let Some(default) = out.lists.first_mut() {
                    default.shelved = dedupe(list.shelved);
                }
                continue;
            }
            if check_name(&list.name).is_err() || out.get(&list.name).is_some() {
                continue;
            }
            let files: Vec<String> = list
                .files
                .into_iter()
                .filter(|f| !f.is_empty() && seen.insert(f.clone()))
                .collect();
            out.lists
                .push(Changelist::new(list.name, files, dedupe(list.shelved)));
        }
        out
    }

    /// Every list, the default one first.
    #[must_use]
    pub fn lists(&self) -> &[Changelist] {
        &self.lists
    }

    /// Whether any named list exists (only then does the panel group).
    #[must_use]
    pub fn has_named(&self) -> bool {
        self.lists.len() > 1
    }

    /// The list named `name` (`""`: the default list).
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Changelist> {
        self.lists.iter().find(|l| l.name == name)
    }

    fn get_mut(&mut self, name: &str) -> Option<&mut Changelist> {
        self.lists.iter_mut().find(|l| l.name == name)
    }

    /// The name of the list `path` belongs to: the named list that claims
    /// it, else `""`, the default list.
    #[must_use]
    pub fn list_of(&self, path: &str) -> &str {
        self.lists
            .iter()
            .find(|l| l.files.iter().any(|f| f == path))
            .map_or("", |l| l.name.as_str())
    }

    /// Make a new, empty named list.
    ///
    /// # Errors
    /// [`ChangelistError::EmptyName`], [`ChangelistError::InvalidName`] or
    /// [`ChangelistError::Exists`].
    pub fn create(&mut self, name: &str) -> Result<(), ChangelistError> {
        let name = name.trim();
        check_name(name)?;
        if self.get(name).is_some() {
            return Err(ChangelistError::Exists);
        }
        self.lists
            .push(Changelist::new(name, Vec::new(), Vec::new()));
        Ok(())
    }

    /// Remove the named list `name`; its files go back to the default list.
    ///
    /// # Errors
    /// [`ChangelistError::Default`] for the default list,
    /// [`ChangelistError::Unknown`] when there is no such list, and
    /// [`ChangelistError::Shelved`] while it has shelved files.
    pub fn remove(&mut self, name: &str) -> Result<(), ChangelistError> {
        if name.is_empty() {
            return Err(ChangelistError::Default);
        }
        let list = self.get(name).ok_or(ChangelistError::Unknown)?;
        if !list.shelved.is_empty() {
            return Err(ChangelistError::Shelved);
        }
        self.lists.retain(|l| l.name != name);
        Ok(())
    }

    /// Move `path` into the list `to` (`""`: back to the default list),
    /// out of whichever list held it.
    ///
    /// # Errors
    /// [`ChangelistError::Unknown`] when there is no list `to`.
    pub fn move_file(&mut self, path: &str, to: &str) -> Result<(), ChangelistError> {
        if self.get(to).is_none() {
            return Err(ChangelistError::Unknown);
        }
        for list in &mut self.lists {
            list.files.retain(|f| f != path);
        }
        if !to.is_empty()
            && let Some(list) = self.get_mut(to)
        {
            list.files.push(path.to_string());
        }
        Ok(())
    }

    /// The changed paths (from `rows`, the `git status` rows) that belong
    /// to the list `name`, in status order.
    #[must_use]
    pub fn changed_files(&self, name: &str, rows: &[FileStatus]) -> Vec<String> {
        rows.iter()
            .filter(|r| self.list_of(&r.path) == name)
            .map(|r| r.path.clone())
            .collect()
    }

    /// `rows` grouped by list: one entry per list, the default list first,
    /// each with its rows in the order given. A named list with no changed
    /// file still has its (empty) entry.
    #[must_use]
    pub fn group<'a>(&self, rows: &[&'a FileStatus]) -> Vec<(&str, Vec<&'a FileStatus>)> {
        self.lists
            .iter()
            .map(|l| {
                let mine = rows
                    .iter()
                    .copied()
                    .filter(|r| self.list_of(&r.path) == l.name)
                    .collect();
                (l.name.as_str(), mine)
            })
            .collect()
    }

    /// Record that `files` of the list `name` were shelved: they leave its
    /// files and join its shelf.
    pub fn shelve(&mut self, name: &str, files: &[String]) {
        if let Some(list) = self.get_mut(name) {
            list.files.retain(|f| !files.contains(f));
            for f in files {
                if !list.shelved.contains(f) {
                    list.shelved.push(f.clone());
                }
            }
        }
    }

    /// Record that the list `name` was unshelved: its shelved files come
    /// back into it (out of any other list), and its shelf is emptied.
    /// Returns the files that came back.
    pub fn unshelve(&mut self, name: &str) -> Vec<String> {
        let back = self
            .get_mut(name)
            .map_or_default(|l| std::mem::take(&mut l.shelved));
        for f in &back {
            // The list exists: it was just found above.
            let _ = self.move_file(f, name);
        }
        back
    }

    /// Forget the assigned paths that are no longer changed (after a
    /// commit, say), so a list does not claim a file forever. `rows` must
    /// be the whole repository's status. Returns whether anything changed.
    pub fn retain_changed(&mut self, rows: &[FileStatus]) -> bool {
        let mut changed = false;
        for list in &mut self.lists {
            let before = list.files.len();
            list.files.retain(|f| rows.iter().any(|r| &r.path == f));
            changed |= list.files.len() != before;
        }
        changed
    }
}

/// Check a new list's name: not empty, at most [`MAX_CHANGELIST_NAME`]
/// characters, no control character.
///
/// # Errors
/// [`ChangelistError::EmptyName`] or [`ChangelistError::InvalidName`].
pub fn check_name(name: &str) -> Result<(), ChangelistError> {
    if name.trim().is_empty() {
        return Err(ChangelistError::EmptyName);
    }
    if name.chars().count() > MAX_CHANGELIST_NAME || name.chars().any(char::is_control) {
        return Err(ChangelistError::InvalidName);
    }
    Ok(())
}

/// `v` without repeated or empty entries, first occurrence kept.
fn dedupe(v: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::BTreeSet::new();
    v.into_iter()
        .filter(|s| !s.is_empty() && seen.insert(s.clone()))
        .collect()
}

/// The staged paths of `rows` that are not in `files`: committing a list
/// whose files are `files` would carry them too, mixing lists, so the host
/// refuses while there are any.
#[must_use]
pub fn commit_blockers(rows: &[FileStatus], files: &[String]) -> Vec<String> {
    rows.iter()
        .filter(|r| r.is_staged() && !files.contains(&r.path))
        .map(|r| r.path.clone())
        .collect()
}

/// The message a stash was made with: `git stash list` shows a
/// `git stash push -m <msg>` stash as `On <branch>: <msg>` (a branch name
/// cannot hold `:`), and a stash made without one as `WIP on …`, which
/// has no shelf name.
#[must_use]
pub fn shelf_name(entry: &StashEntry) -> Option<&str> {
    entry
        .message
        .strip_prefix("On ")
        .and_then(|rest| rest.split_once(": "))
        .map(|(_, msg)| msg)
}

/// The stash message prefix a shelf carries, the same in every UI language.
pub const SHELF_PREFIX: &str = "vix changelist: ";

/// The stash message the default list's shelf carries.
pub const DEFAULT_SHELF_MESSAGE: &str = "vix changelist (default)";

/// The stash message the list `name` is shelved under (`""`: the default
/// list). It comes from the list's stored name only, never from the UI
/// language, so a shelf made in one locale is found in any other.
#[must_use]
pub fn shelf_message(name: &str) -> String {
    if name.is_empty() {
        DEFAULT_SHELF_MESSAGE.to_string()
    } else {
        format!("{SHELF_PREFIX}{name}")
    }
}

/// The index of the most recent stash shelved for the list `name` (`""`:
/// the default list), found by its [`shelf_message`].
#[must_use]
pub fn find_shelf(entries: &[StashEntry], name: &str) -> Option<usize> {
    let message = shelf_message(name);
    entries
        .iter()
        .filter(|e| shelf_name(e) == Some(message.as_str()))
        .map(|e| e.index)
        .min()
}

#[cfg(feature = "process")]
/// Stage exactly `paths` (`git add -A -- <paths>`): new, changed and
/// deleted files alike. Paths are relative to `dir`.
///
/// # Errors
/// git's stderr on failure; [`GitError::InvalidArgument`] for no paths.
pub fn stage_paths(dir: &Path, paths: &[String]) -> Result<(), GitError> {
    if paths.is_empty() {
        return Err(GitError::InvalidArgument("no paths to stage".into()));
    }
    let mut args: Vec<&str> = vec!["add", "-A", "--"];
    args.extend(paths.iter().map(String::as_str));
    crate::run(dir, &args).map(drop)
}

#[cfg(feature = "process")]
/// Shelve `paths`: `git stash push --include-untracked -m <message> --
/// <paths>`, which stashes only those paths (new files too) and leaves
/// every other change where it is. Paths are relative to `dir`.
///
/// # Errors
/// git's stderr on failure; [`GitError::InvalidArgument`] for no paths or
/// an empty message or one with a control character.
pub fn stash_push_paths(dir: &Path, message: &str, paths: &[String]) -> Result<(), GitError> {
    if paths.is_empty() {
        return Err(GitError::InvalidArgument("no paths to shelve".into()));
    }
    if message.trim().is_empty() || message.chars().any(char::is_control) {
        return Err(GitError::InvalidArgument("invalid shelf message".into()));
    }
    let mut args: Vec<&str> = vec!["stash", "push", "--include-untracked", "-m", message, "--"];
    args.extend(paths.iter().map(String::as_str));
    crate::run(dir, &args).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse_status;

    fn lists<const N: usize>(names: [&str; N]) -> Changelists {
        let mut c = Changelists::new();
        for n in names {
            c.create(n).unwrap();
        }
        c
    }

    #[test]
    fn a_new_set_has_only_the_default_list_and_names_are_checked() {
        let mut c = Changelists::new();
        assert!(!c.has_named());
        assert_eq!(c.lists().len(), 1);
        assert!(c.lists()[0].is_default());
        assert_eq!(c.create("  "), Err(ChangelistError::EmptyName));
        assert_eq!(c.create("a\nb"), Err(ChangelistError::InvalidName));
        assert_eq!(
            c.create(&"x".repeat(MAX_CHANGELIST_NAME + 1)),
            Err(ChangelistError::InvalidName)
        );
        c.create(" feature ").unwrap();
        assert_eq!(c.create("feature"), Err(ChangelistError::Exists));
        assert!(c.has_named());
        assert_eq!(c.lists()[1].name, "feature");
    }

    #[test]
    fn files_move_between_lists_and_group_with_the_status_rows() {
        let mut c = lists(["feature", "docs"]);
        c.move_file("a.rs", "feature").unwrap();
        c.move_file("README.md", "docs").unwrap();
        c.move_file("a.rs", "docs").unwrap();
        assert_eq!(c.list_of("a.rs"), "docs");
        assert_eq!(c.list_of("b.rs"), "");
        assert_eq!(c.move_file("a.rs", "nope"), Err(ChangelistError::Unknown));
        c.move_file("README.md", "").unwrap();
        assert_eq!(c.list_of("README.md"), "");

        let rows = parse_status(" M a.rs\n M b.rs\n?? README.md\n");
        let refs: Vec<&FileStatus> = rows.iter().collect();
        let grouped: Vec<(&str, Vec<&str>)> = c
            .group(&refs)
            .into_iter()
            .map(|(n, r)| (n, r.iter().map(|s| s.path.as_str()).collect()))
            .collect();
        assert_eq!(
            grouped,
            [
                ("", vec!["b.rs", "README.md"]),
                ("feature", vec![]),
                ("docs", vec!["a.rs"]),
            ]
        );
        assert_eq!(c.changed_files("docs", &rows), ["a.rs"]);
        assert_eq!(c.changed_files("", &rows), ["b.rs", "README.md"]);
    }

    #[test]
    fn removing_a_list_returns_its_files_to_the_default_one() {
        let mut c = lists(["feature"]);
        c.move_file("a.rs", "feature").unwrap();
        assert_eq!(c.remove(""), Err(ChangelistError::Default));
        assert_eq!(c.remove("nope"), Err(ChangelistError::Unknown));
        c.shelve("feature", &["a.rs".to_string()]);
        assert_eq!(c.remove("feature"), Err(ChangelistError::Shelved));
        assert_eq!(c.unshelve("feature"), ["a.rs"]);
        c.remove("feature").unwrap();
        assert_eq!(c.list_of("a.rs"), "");
        assert!(!c.has_named());
    }

    #[test]
    fn shelving_moves_files_to_the_shelf_and_unshelving_brings_them_back() {
        let mut c = lists(["feature", "other"]);
        c.move_file("a.rs", "feature").unwrap();
        c.move_file("b.rs", "feature").unwrap();
        c.shelve("feature", &["a.rs".to_string()]);
        assert_eq!(c.get("feature").unwrap().files, ["b.rs"]);
        assert_eq!(c.get("feature").unwrap().shelved, ["a.rs"]);
        // Meanwhile the path was put in another list: unshelving takes it back.
        c.move_file("a.rs", "other").unwrap();
        assert_eq!(c.unshelve("feature"), ["a.rs"]);
        assert_eq!(c.list_of("a.rs"), "feature");
        assert_eq!(c.get("feature").unwrap().shelved, Vec::<String>::new());
        // The default list keeps a shelf too, and its files stay unassigned.
        c.shelve("", &["c.rs".to_string()]);
        assert_eq!(c.get("").unwrap().shelved, ["c.rs"]);
        assert_eq!(c.unshelve(""), ["c.rs"]);
        assert_eq!(c.list_of("c.rs"), "");
    }

    #[test]
    fn saved_lists_are_normalized_when_read_back() {
        let c = Changelists::from_lists(vec![
            Changelist::new("feature", vec!["a.rs".into(), "a.rs".into()], vec![]),
            Changelist::new("", vec!["ignored.rs".into()], vec!["s.rs".into()]),
            Changelist::new("feature", vec!["b.rs".into()], vec![]),
            Changelist::new("bad\u{7}", vec!["c.rs".into()], vec![]),
            Changelist::new("docs", vec!["a.rs".into(), "d.md".into()], vec![]),
        ]);
        let names: Vec<&str> = c.lists().iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["", "feature", "docs"]);
        assert_eq!(c.get("").unwrap().files, Vec::<String>::new());
        assert_eq!(c.get("").unwrap().shelved, ["s.rs"]);
        assert_eq!(c.get("feature").unwrap().files, ["a.rs"]);
        assert_eq!(c.get("docs").unwrap().files, ["d.md"]);
    }

    #[test]
    fn retain_changed_forgets_files_that_are_no_longer_changed() {
        let mut c = lists(["feature"]);
        c.move_file("a.rs", "feature").unwrap();
        c.move_file("b.rs", "feature").unwrap();
        let rows = parse_status(" M b.rs\n");
        assert!(c.retain_changed(&rows));
        assert_eq!(c.get("feature").unwrap().files, ["b.rs"]);
        assert!(!c.retain_changed(&rows));
    }

    #[test]
    fn commit_blockers_are_staged_files_of_other_lists() {
        let rows = parse_status("M  a.rs\nMM b.rs\n M c.rs\nA  d.rs\n");
        let mine = vec!["a.rs".to_string(), "c.rs".to_string()];
        assert_eq!(commit_blockers(&rows, &mine), ["b.rs", "d.rs"]);
        let all: Vec<String> = rows.iter().map(|r| r.path.clone()).collect();
        assert_eq!(commit_blockers(&rows, &all), Vec::<String>::new());
    }

    #[test]
    fn shelves_are_found_by_the_stash_message() {
        let entries = crate::parse_stash_list(
            "stash@{0}: WIP on main: 1a2b3c4 subject\n\
             stash@{1}: On main: feature\n\
             stash@{2}: On topic: feature: part two\n\
             stash@{3}: On main: feature\n",
        );
        assert_eq!(shelf_name(&entries[0]), None);
        assert_eq!(shelf_name(&entries[1]), Some("feature"));
        assert_eq!(shelf_name(&entries[2]), Some("feature: part two"));
        assert_eq!(
            find_shelf(&entries, "feature"),
            None,
            "a bare name is not a shelf"
        );
        let shelves = crate::parse_stash_list(
            "stash@{0}: On main: vix changelist: docs\n\
             stash@{1}: On main: vix changelist (default)\n\
             stash@{2}: On topic: vix changelist: feature\n\
             stash@{3}: On main: vix changelist: feature\n",
        );
        assert_eq!(find_shelf(&shelves, "feature"), Some(2));
        assert_eq!(find_shelf(&shelves, "docs"), Some(0));
        assert_eq!(find_shelf(&shelves, ""), Some(1));
        assert_eq!(find_shelf(&shelves, "other"), None);
    }

    #[test]
    fn shelf_messages_are_fixed_strings_whatever_the_ui_language() {
        assert_eq!(shelf_message(""), "vix changelist (default)");
        assert_eq!(shelf_message("feature"), "vix changelist: feature");
        // A list named like the default's message is still a different shelf.
        assert_ne!(shelf_message("(default)"), shelf_message(""));
    }
}

//! **Git → Code Owners** and the file-information panel's *Code owners* row
//! (T800i): find the repository's `CODEOWNERS` file (the first of
//! `.github/`, the top level, `docs/`, `.gitlab/`), parse it with the pure
//! `vix_git::CodeOwners`, and match the active file against it. Everything
//! is read through the workspace's authority, so it works on a remote
//! workspace too. Spec: `crates/vix-git/spec/index.md`, "Code owners".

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
use crate::git::{CODEOWNERS_LOCATIONS, CodeOwners, MAX_CODEOWNERS_BYTES, OwnerMatch};

/// What looking up the active file's code owners found.
#[derive(Debug)]
pub(crate) enum OwnersLookup {
    /// The active tab is not a file inside the workspace.
    NoPath,
    /// The repository has no `CODEOWNERS` file.
    NoCodeowners,
    /// The `CODEOWNERS` file (repository-relative) could not be read.
    Unreadable { file: String, error: String },
    /// The file was read; `matches` is empty when no rule names the path.
    Found {
        /// The `CODEOWNERS` file, relative to the repository top level.
        file: String,
        /// The active file, relative to the repository top level.
        path: String,
        /// One entry per section with a matching rule.
        matches: Vec<OwnerMatch>,
    },
}

impl OwnersLookup {
    /// The owner groups of a `Found` lookup in the shape the panel row takes.
    fn groups(matches: &[OwnerMatch]) -> Vec<(Option<&str>, &[String])> {
        matches
            .iter()
            .map(|m| (m.section.as_deref(), m.owners.as_slice()))
            .collect()
    }
}

impl App {
    /// The repository's top level and the workspace root's path below it
    /// (`services/p2/`, empty at the top). Without the `git` capability, or
    /// outside a working tree, the workspace root stands for the top level.
    fn code_owners_repo(&self) -> (PathBuf, String) {
        #[cfg(feature = "git")]
        if let (Some(top), Some(prefix)) = (
            crate::git::repo_toplevel(&self.root),
            crate::git::workspace_prefix(&self.root),
        ) {
            return (top, prefix);
        }
        (self.root.clone(), String::new())
    }

    /// Look up who owns the active file (T800i).
    pub(crate) fn code_owners_for_active(&self) -> OwnersLookup {
        let Some(path) = self.editor.active_tab().and_then(|t| t.path.clone()) else {
            return OwnersLookup::NoPath;
        };
        let Some(rel) = self.path_under_root(&path) else {
            return OwnersLookup::NoPath;
        };
        let (top, prefix) = self.code_owners_repo();
        let rel = rel.to_string_lossy().replace('\\', "/");
        let path = format!("{prefix}{rel}");
        let auth = crate::authority::current();
        let full: Vec<PathBuf> = CODEOWNERS_LOCATIONS.iter().map(|l| top.join(l)).collect();
        let refs: Vec<&Path> = full.iter().map(PathBuf::as_path).collect();
        let stats = auth.metadata_batch(&refs);
        let Some((file, at)) = CODEOWNERS_LOCATIONS
            .iter()
            .zip(&full)
            .zip(stats)
            .find_map(|((l, p), s)| s.ok().map(|_| (*l, p)))
        else {
            return OwnersLookup::NoCodeowners;
        };
        match auth.read_text_guarded(at, MAX_CODEOWNERS_BYTES) {
            Ok(text) => OwnersLookup::Found {
                file: file.to_string(),
                matches: CodeOwners::parse(&text.text).owners_of(&path),
                path,
            },
            Err(e) => OwnersLookup::Unreadable {
                file: file.to_string(),
                error: e.to_string(),
            },
        }
    }

    /// The file-information panel's *Code owners* row, when the repository
    /// has a `CODEOWNERS` file that could be read.
    pub(crate) fn code_owners_info_row(&self) -> Option<crate::file_information_panel::Row> {
        match self.code_owners_for_active() {
            OwnersLookup::Found { matches, .. } => Some(
                crate::file_information_panel::code_owners_row(&OwnersLookup::groups(&matches)),
            ),
            _ => None,
        }
    }

    /// `git.code_owners` (**Git → Code Owners**): say on the status line who
    /// owns the active file, and which `CODEOWNERS` file says so.
    pub(crate) fn show_code_owners(&mut self) {
        self.status = match self.code_owners_for_active() {
            OwnersLookup::NoPath => t!("status.code_owners_no_path").to_string(),
            OwnersLookup::NoCodeowners => t!("status.code_owners_no_file").to_string(),
            OwnersLookup::Unreadable { file, error } => {
                t!("status.code_owners_unreadable", file = file, error = error).to_string()
            }
            OwnersLookup::Found {
                file,
                path,
                matches,
            } if matches.is_empty() => {
                t!("status.code_owners_unowned", path = path, file = file).to_string()
            }
            OwnersLookup::Found {
                file,
                path,
                matches,
            } => {
                let lines: Vec<String> = matches.iter().map(|m| m.line.to_string()).collect();
                t!(
                    "status.code_owners",
                    path = path,
                    owners = crate::file_information_panel::code_owners_value(
                        &OwnersLookup::groups(&matches)
                    ),
                    file = file,
                    lines = lines.join(", ")
                )
                .to_string()
            }
        };
    }
}

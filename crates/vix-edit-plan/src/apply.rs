//! Carrying a plan out against a host: [`apply`].

use std::path::{Path, PathBuf};

use crate::{EditPlan, FileOp};

/// A file's text as the host sees it now.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Current {
    /// Its text: an open buffer's (unsaved work included) or the file's.
    Text(String),
    /// It does not exist.
    Missing,
    /// It is open read-only, so no edit may change it.
    ReadOnly,
    /// It exists but could not be read, with the reason.
    Unreadable(String),
}

/// Where a [`Target::write`] put the new text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Wrote {
    /// To the file, through the host's file authority.
    Disk,
    /// To an open buffer only, left unsaved.
    Buffer,
}

/// The host a plan is applied to: the App shell's open buffers over its
/// file authority, or an in-memory stand-in in a test. Each method acts on
/// one file and says what happened; the policy (which buffer is changed in
/// place, which file is written) is the host's.
pub trait Target {
    /// The text `path` holds now.
    fn current(&mut self, path: &Path) -> Current;
    /// Replace `path`'s text `before` (what [`Target::current`] just gave)
    /// with `after`.
    ///
    /// # Errors
    /// The reason the write failed.
    fn write(&mut self, path: &Path, before: &str, after: &str) -> Result<Wrote, String>;
    /// Whether `path` exists.
    fn exists(&mut self, path: &Path) -> bool;
    /// Create (or replace) `path` holding `text`.
    ///
    /// # Errors
    /// The reason it could not be created.
    fn create(&mut self, path: &Path, text: &str) -> Result<(), String>;
    /// Rename `from` to `to`.
    ///
    /// # Errors
    /// The reason it could not be renamed.
    fn rename(&mut self, from: &Path, to: &Path) -> Result<(), String>;
    /// Delete `path`.
    ///
    /// # Errors
    /// The reason it could not be deleted.
    fn remove(&mut self, path: &Path) -> Result<(), String>;
}

/// Why an operation was skipped.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Skip {
    /// The file's text is not the text the plan was made from.
    Changed,
    /// The file is gone (or, for a rename, its source is).
    Missing,
    /// The file is open read-only.
    ReadOnly,
    /// The file could not be read, with the reason.
    Unreadable(String),
    /// A create or rename would replace a file the plan did not mean to.
    Exists,
    /// The write, create, rename or delete failed, with the reason.
    Failed(String),
}

/// What one operation did.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum FileOutcome {
    /// The new text was written to the file.
    Written,
    /// The new text went to an open buffer only.
    Buffered,
    /// The change left the text as it was, so nothing was written.
    Unchanged,
    /// The file was created.
    Created,
    /// The file was renamed.
    Renamed,
    /// The file was deleted.
    Deleted,
    /// Nothing was done, and why.
    Skipped(Skip),
}

impl FileOutcome {
    /// Whether the operation changed something.
    #[must_use]
    pub fn changed(&self) -> bool {
        matches!(
            self,
            Self::Written | Self::Buffered | Self::Created | Self::Renamed | Self::Deleted
        )
    }
}

/// What applying a plan did: one entry per operation, in plan order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Outcome {
    /// Each operation's path (a rename's current path) and what it did.
    pub files: Vec<(PathBuf, FileOutcome)>,
}

impl Outcome {
    /// The paths whose operation changed something.
    pub fn changed(&self) -> impl Iterator<Item = &Path> {
        self.files
            .iter()
            .filter(|(_, o)| o.changed())
            .map(|(p, _)| p.as_path())
    }

    /// The skipped paths, each with why.
    pub fn skipped(&self) -> impl Iterator<Item = (&Path, &Skip)> {
        self.files.iter().filter_map(|(p, o)| match o {
            FileOutcome::Skipped(why) => Some((p.as_path(), why)),
            _ => None,
        })
    }
}

/// Apply `plan` to `target`, operation by operation, in order.
///
/// An edit or delete whose file no longer holds the text its fingerprint was
/// taken of is skipped as [`Skip::Changed`] and nothing else about it
/// changes; so is a missing, read-only or unreadable file. A create or
/// rename that would replace an existing file is skipped unless the plan
/// says to overwrite. Every operation gets one [`FileOutcome`].
pub fn apply(plan: &EditPlan, target: &mut impl Target) -> Outcome {
    let mut out = Outcome::default();
    for op in &plan.ops {
        let outcome = match op {
            FileOp::Edit {
                path,
                source,
                change,
            } => match checked_text(target, path, *source) {
                Err(skip) => FileOutcome::Skipped(skip),
                Ok(before) => {
                    let after = change.apply(&before);
                    if after == before {
                        FileOutcome::Unchanged
                    } else {
                        match target.write(path, &before, &after) {
                            Ok(Wrote::Disk) => FileOutcome::Written,
                            Ok(Wrote::Buffer) => FileOutcome::Buffered,
                            Err(e) => FileOutcome::Skipped(Skip::Failed(e)),
                        }
                    }
                }
            },
            FileOp::Create {
                path,
                text,
                overwrite,
            } => {
                if !overwrite && target.exists(path) {
                    FileOutcome::Skipped(Skip::Exists)
                } else {
                    done(target.create(path, text), FileOutcome::Created)
                }
            }
            FileOp::Rename {
                from,
                to,
                overwrite,
            } => {
                if !target.exists(from) {
                    FileOutcome::Skipped(Skip::Missing)
                } else if !overwrite && target.exists(to) {
                    FileOutcome::Skipped(Skip::Exists)
                } else {
                    done(target.rename(from, to), FileOutcome::Renamed)
                }
            }
            FileOp::Delete { path, source } => match checked_text(target, path, *source) {
                Err(skip) => FileOutcome::Skipped(skip),
                Ok(_) => done(target.remove(path), FileOutcome::Deleted),
            },
        };
        out.files.push((op.path().to_path_buf(), outcome));
    }
    out
}

/// `path`'s current text, when it is still the text `source` was taken of.
fn checked_text(
    target: &mut impl Target,
    path: &Path,
    source: Option<crate::Fingerprint>,
) -> Result<String, Skip> {
    match target.current(path) {
        Current::Text(text) if source.is_none_or(|f| f.matches(&text)) => Ok(text),
        Current::Text(_) => Err(Skip::Changed),
        Current::Missing => Err(Skip::Missing),
        Current::ReadOnly => Err(Skip::ReadOnly),
        Current::Unreadable(why) => Err(Skip::Unreadable(why)),
    }
}

/// `ok` when `result` succeeded, else the failure.
fn done(result: Result<(), String>, ok: FileOutcome) -> FileOutcome {
    match result {
        Ok(()) => ok,
        Err(e) => FileOutcome::Skipped(Skip::Failed(e)),
    }
}

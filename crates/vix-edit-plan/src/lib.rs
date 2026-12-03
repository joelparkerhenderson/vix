//! One plan for every multi-file edit (T923).
//!
//! An [`EditPlan`] describes an edit as data: which files change, how (whole
//! new text, or ranges with their new text), a [`Fingerprint`] of the text
//! each change was planned from, and the files to create, rename or delete.
//! It does nothing by itself, so it can be previewed, tested, or handed to
//! another process. [`apply`] carries a plan out against a [`Target`] (the
//! host: the App shell's open buffers and its file authority), skips each
//! target whose text is no longer the text the plan was made from, and
//! returns one [`FileOutcome`] per operation.
//!
//! Replace in Files, Structural Replace in Workspace, the editable search
//! results, language-server workspace edits and coding-agent writes all build
//! this one type. Spec: `crates/vix-edit-plan/spec/index.md`.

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

mod apply;
mod change;

pub use apply::{Current, FileOutcome, Outcome, Skip, Target, Wrote, apply};
pub use change::{Change, Encoding, Position, RangeEdit};

/// A fingerprint of a text: the version of a file a change was planned
/// from. A content hash (64-bit FNV-1a over the UTF-8 bytes) rather than a
/// modification time, so a rewrite within the clock's resolution, or one
/// that keeps the size, is still noticed. The same text gives the same
/// fingerprint in every process and on every platform, so a plan can be
/// checked by a process other than the one that made it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Fingerprint(u64);

impl Fingerprint {
    /// The FNV-1a offset basis.
    const BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    /// The FNV-1a prime.
    const PRIME: u64 = 0x0100_0000_01b3;

    /// The fingerprint of `text`.
    #[must_use]
    pub fn of(text: &str) -> Self {
        let mut hash = Self::BASIS;
        for b in text.bytes() {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(Self::PRIME);
        }
        Self(hash)
    }

    /// The raw 64-bit value, to store or send.
    #[must_use]
    pub fn value(self) -> u64 {
        self.0
    }

    /// A fingerprint from a stored [`value`](Self::value).
    #[must_use]
    pub fn from_value(value: u64) -> Self {
        Self(value)
    }

    /// Whether `text` is the text this fingerprint was taken of.
    #[must_use]
    pub fn matches(self, text: &str) -> bool {
        Self::of(text) == self
    }
}

/// One operation of a plan.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum FileOp {
    /// Change an existing file's text.
    Edit {
        /// The file.
        path: PathBuf,
        /// The text the change was planned from; `None` when the planner
        /// could not read it (the change then applies to whatever is there,
        /// and an unreadable file is reported).
        source: Option<Fingerprint>,
        /// The change.
        change: Change,
    },
    /// Create a file with `text`.
    Create {
        /// The new file.
        path: PathBuf,
        /// Its contents.
        text: String,
        /// Replace a file already there (otherwise it is skipped).
        overwrite: bool,
    },
    /// Rename (move) a file.
    Rename {
        /// The file now.
        from: PathBuf,
        /// Its new path.
        to: PathBuf,
        /// Replace a file already at `to` (otherwise it is skipped).
        overwrite: bool,
    },
    /// Delete a file.
    Delete {
        /// The file.
        path: PathBuf,
        /// The text it was planned to be deleted at; `None` deletes it
        /// whatever it holds.
        source: Option<Fingerprint>,
    },
}

impl FileOp {
    /// An [`FileOp::Edit`] of `path`, planned from the text `source` was
    /// taken of.
    #[must_use]
    pub fn edit(path: impl Into<PathBuf>, source: Option<Fingerprint>, change: Change) -> Self {
        Self::Edit {
            path: path.into(),
            source,
            change,
        }
    }

    /// A [`FileOp::Create`] of `path` holding `text`.
    #[must_use]
    pub fn create(path: impl Into<PathBuf>, text: impl Into<String>, overwrite: bool) -> Self {
        Self::Create {
            path: path.into(),
            text: text.into(),
            overwrite,
        }
    }

    /// A [`FileOp::Rename`] of `from` to `to`.
    #[must_use]
    pub fn rename(from: impl Into<PathBuf>, to: impl Into<PathBuf>, overwrite: bool) -> Self {
        Self::Rename {
            from: from.into(),
            to: to.into(),
            overwrite,
        }
    }

    /// A [`FileOp::Delete`] of `path`.
    #[must_use]
    pub fn delete(path: impl Into<PathBuf>, source: Option<Fingerprint>) -> Self {
        Self::Delete {
            path: path.into(),
            source,
        }
    }

    /// The file the operation acts on (for a rename, its current path).
    #[must_use]
    pub fn path(&self) -> &Path {
        match self {
            Self::Edit { path, .. } | Self::Create { path, .. } | Self::Delete { path, .. } => path,
            Self::Rename { from, .. } => from,
        }
    }

    /// The fingerprint the operation was planned from, if any.
    #[must_use]
    pub fn source(&self) -> Option<Fingerprint> {
        match self {
            Self::Edit { source, .. } | Self::Delete { source, .. } => *source,
            Self::Create { .. } | Self::Rename { .. } => None,
        }
    }
}

/// A multi-file edit described as data: its operations, applied in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct EditPlan {
    /// The operations, in the order they apply.
    pub ops: Vec<FileOp>,
}

impl EditPlan {
    /// An empty plan.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Append `op`.
    pub fn push(&mut self, op: FileOp) {
        self.ops.push(op);
    }

    /// The operations, in order.
    #[must_use]
    pub fn ops(&self) -> &[FileOp] {
        &self.ops
    }

    /// Whether the plan does nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }

    /// How many operations the plan holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.ops.len()
    }

    /// The paths the plan touches, in order (a rename gives its current path).
    pub fn paths(&self) -> impl Iterator<Item = &Path> {
        self.ops.iter().map(FileOp::path)
    }
}

impl FromIterator<FileOp> for EditPlan {
    fn from_iter<I: IntoIterator<Item = FileOp>>(iter: I) -> Self {
        Self {
            ops: iter.into_iter().collect(),
        }
    }
}

#[cfg(test)]
mod tests;

//! Shared readers for the repository tests that check what documentation
//! says about tests: the App acceptance table (`acceptance_links.rs`, T813),
//! every test a spec names (`spec_test_names.rs`, T920), the VS Code
//! migration ledger (`vscode_ledger.rs`, T890) and the upstream keymap tables
//! (`keymap_upstream.rs`, T904).
//!
//! A test is named in one of two forms (see `spec/test/index.md`,
//! "Every test a spec names exists"):
//!
//! - `<path>.rs::<name>`: a `#[test]` function `name` in that file, the
//!   path from the repository root;
//! - `<module>::<name>`: a `#[test]` function `name` in a file called
//!   `<module>.rs` under a `tests/` directory of `tui/`, a crate or a GUI
//!   (`tui/tests/integration/<module>.rs` for most App tests).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// The repository root (this test package lives in `tui/`).
pub fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("tui/ has a parent")
        .to_path_buf()
}

/// The targets of the markdown links in `cell`.
pub fn links(cell: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = cell;
    while let Some(start) = rest.find("](") {
        let after = &rest[start + 2..];
        let Some(end) = after.find(')') else { break };
        out.push(&after[..end]);
        rest = &after[end..];
    }
    out
}

/// The backticked code spans of `text`, in order.
pub fn code_spans(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    for line in text.lines() {
        let parts: Vec<&str> = line.split('`').collect();
        // Text, then alternating span and text: a span is closed when a part
        // follows it.
        let mut i = 1;
        while i + 1 < parts.len() {
            out.push(parts[i]);
            i += 2;
        }
    }
    out
}

/// The names of the `#[test]` (or `#[tokio::test]`) functions in `source`.
pub fn test_fns(source: &str) -> BTreeSet<String> {
    let lines: Vec<&str> = source.lines().collect();
    let mut out = BTreeSet::new();
    for (i, line) in lines.iter().enumerate() {
        let code = line.trim_start();
        let code = code.strip_prefix("pub ").unwrap_or(code);
        let code = code.strip_prefix("async ").unwrap_or(code);
        let Some(rest) = code.strip_prefix("fn ") else {
            continue;
        };
        let Some(name) = rest.split(['(', '<']).next() else {
            continue;
        };
        let attrs = lines[..i]
            .iter()
            .rev()
            .map(|l| l.trim())
            .take_while(|l| l.starts_with("#[") || l.starts_with("///") || l.starts_with("//"));
        if attrs
            .into_iter()
            .any(|l| l == "#[test]" || l.starts_with("#[tokio::test"))
        {
            out.insert(name.to_string());
        }
    }
    out
}

/// A reference to a test, as a document writes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TestRef {
    /// `<path>.rs::<name>`.
    InFile {
        /// The file, from the repository root.
        path: String,
        /// The test function.
        name: String,
    },
    /// `<module>::<name>`.
    InModule {
        /// The file stem of a file under a `tests/` directory.
        module: String,
        /// The test function.
        name: String,
    },
}

impl TestRef {
    /// The reference written in `span` (backticks already removed), if it
    /// has either form's shape. Shape only: whether it names a real test is
    /// [`TestIndex::check`]'s job.
    pub fn parse(span: &str) -> Option<Self> {
        let (head, name) = span.rsplit_once("::")?;
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return None;
        }
        if let Some(path) = head.strip_suffix(".rs") {
            if path.contains(char::is_whitespace) || path.contains("::") {
                return None;
            }
            return Some(Self::InFile {
                path: path.to_string(),
                name: name.to_string(),
            });
        }
        if head.is_empty()
            || !head
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        {
            return None;
        }
        Some(Self::InModule {
            module: head.to_string(),
            name: name.to_string(),
        })
    }
}

/// Every test function under the `tests/` directories, by file stem.
#[derive(Debug, Default)]
pub struct TestIndex {
    root: PathBuf,
    by_module: BTreeMap<String, BTreeSet<String>>,
}

/// Every `.rs` file under `dir`, recursively, skipping build output.
fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path
                .file_name()
                .is_some_and(|n| n == "target" || n == "node_modules")
            {
                continue;
            }
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

impl TestIndex {
    /// Read every `tests/` directory of `tui/`, `crates/*/` and `gui/*/`.
    pub fn build(root: &Path) -> Self {
        let mut dirs = vec![root.join("tui/tests")];
        for group in ["crates", "gui"] {
            if let Ok(entries) = fs::read_dir(root.join(group)) {
                for entry in entries.flatten() {
                    dirs.push(entry.path().join("tests"));
                }
            }
        }
        let mut files = Vec::new();
        for dir in dirs {
            rust_files(&dir, &mut files);
        }
        let mut index = Self {
            root: root.to_path_buf(),
            by_module: BTreeMap::new(),
        };
        for file in files {
            let Some(stem) = file.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let source = fs::read_to_string(&file).unwrap_or_default();
            index
                .by_module
                .entry(stem.to_string())
                .or_default()
                .extend(test_fns(&source));
        }
        index
    }

    /// An index of the given modules, for a checker's own unit test.
    pub fn from_modules(root: &Path, modules: &[(&str, &[&str])]) -> Self {
        Self {
            root: root.to_path_buf(),
            by_module: modules
                .iter()
                .map(|(m, names)| {
                    (
                        (*m).to_string(),
                        names.iter().map(|n| (*n).to_string()).collect(),
                    )
                })
                .collect(),
        }
    }

    /// Whether some file called `<module>.rs` under a `tests/` directory
    /// exists.
    pub fn is_test_module(&self, module: &str) -> bool {
        self.by_module.contains_key(module)
    }

    /// `Ok` when `reference` names a real test, else why not.
    pub fn check(&self, reference: &TestRef) -> Result<(), String> {
        match reference {
            TestRef::InModule { module, name } => match self.by_module.get(module) {
                None => Err(format!("no {module}.rs under a tests/ directory")),
                Some(names) if names.contains(name) => Ok(()),
                Some(_) => Err(format!("no #[test] fn {name} in any tests/**/{module}.rs")),
            },
            TestRef::InFile { path, name } => {
                let file = self.root.join(format!("{path}.rs"));
                let Ok(source) = fs::read_to_string(&file) else {
                    return Err(format!("{path}.rs does not exist"));
                };
                if test_fns(&source).contains(name) {
                    Ok(())
                } else {
                    Err(format!("no #[test] fn {name} in {path}.rs"))
                }
            }
        }
    }
}

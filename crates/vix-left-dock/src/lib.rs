//! State for the left dock: the file explorer's lazily-expanded directory tree,
//! its selection, multi-selection, and scroll offset.
//!
//! Pure logic over `std::fs` — the host (the `vix` app) renders the tree and
//! routes keys/clicks/file operations; this crate owns the tree state.
//!
//! The tree is *flattened*: [`Explorer::nodes`] is the list of rows currently
//! visible (a depth-first walk that only descends into expanded directories),
//! rebuilt from disk by [`Explorer::rebuild`]. The expansion set and the
//! multi-selection are stored as paths rather than indexes so they survive a
//! rebuild. All directory reads go through `vix_authority`, so the same code
//! lists a remote workspace. Dotfiles are always hidden.
//!
//! Listing is bounded, so a directory with hundreds of thousands of entries
//! cannot freeze the host: one listing reads at most [`DIR_SCAN_CAP`] entries
//! of a directory and shows at most [`DIR_ROW_CAP`] of them, the first in sort
//! order; the rest are summed up in one "more not shown" row
//! ([`Explorer::hidden_at`]).
//!
//! Owning spec: `crates/vix-left-dock/spec/index.md`.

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

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Most rows one directory shows: the file finder's first pass (5,000,
/// `crates/vix-palette/spec`, "File index"). The rest are summed up in one
/// "more not shown" row.
pub const DIR_ROW_CAP: usize = 5_000;

/// Most entries of one directory read per listing: the file finder index's
/// safety cap (150,000). Past it the directory is not listed any further, and
/// its "more not shown" count is a lower bound.
pub const DIR_SCAN_CAP: usize = 150_000;

/// What a "more not shown" row stands for: the entries of one directory past
/// [`DIR_ROW_CAP`] (or the cap set with [`Explorer::set_dir_caps`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Hidden {
    /// How many listed entries are not shown.
    pub count: usize,
    /// The directory holds more than [`DIR_SCAN_CAP`] entries, so it was not
    /// listed in full and `count` is only a lower bound.
    pub at_least: bool,
}

/// A visible row in the flattened tree.
pub struct Node {
    /// Absolute path of this entry.
    pub path: PathBuf,
    /// File or directory name (no parent path).
    pub name: String,
    /// Indentation depth from the root.
    pub depth: usize,
    /// Whether this entry is a directory (following symlinks).
    pub is_dir: bool,
    /// Whether this entry is a symbolic link (the link itself, not its target).
    pub is_symlink: bool,
    /// Whether this directory is currently expanded.
    pub expanded: bool,
}

/// The file-explorer tree and its selection/scroll state.
pub struct Explorer {
    /// Workspace root the tree is rooted at.
    pub root: PathBuf,
    /// Flattened list of currently visible rows.
    pub nodes: Vec<Node>,
    /// Index of the highlighted row.
    pub selected: usize,
    /// First visible row, kept in sync with the rendered viewport so mouse
    /// clicks map to the correct node.
    pub top: usize,
    /// Multi-selection (paths, so it survives a rebuild). Empty means "just the
    /// cursor row".
    pub marked: std::collections::HashSet<PathBuf>,
    /// Anchor row for Shift+Up/Down range selection. A row *index*, so it is
    /// only meaningful until the next [`Explorer::rebuild`].
    anchor: usize,
    /// Directories the user has expanded (by path, so it survives rebuilds;
    /// seeded with the root so the top level is open).
    expanded: std::collections::HashSet<PathBuf>,
    /// Original "include" filter text (kept so the prompt can show/reseed it).
    pub include_filter: String,
    /// Original "exclude" filter text.
    pub exclude_filter: String,
    /// Compiled include regex: when set, only files whose relative path matches
    /// are shown.
    include: Option<regex::Regex>,
    /// Compiled exclude regex: files whose relative path matches are hidden.
    exclude: Option<regex::Regex>,
    /// Most rows shown per directory ([`DIR_ROW_CAP`] unless set).
    row_cap: usize,
    /// Most entries read per directory ([`DIR_SCAN_CAP`] unless set).
    scan_cap: usize,
    /// "More not shown" rows: row index → what it stands for. Such a row's
    /// node carries its directory's path, an empty name and no flags.
    more: HashMap<usize, Hidden>,
}

/// `a - b`, or the declared `fallback` when it would go below zero. The
/// fallback is a parameter so each call names the declaration it comes from;
/// written inline, `checked_sub(..).unwrap_or(0)` is rewritten by Clippy to
/// `saturating_sub`, which the checked-arithmetic spec forbids.
fn sub_or(a: usize, b: usize, fallback: usize) -> usize {
    a.checked_sub(b).unwrap_or(fallback)
}

/// `a + b`, or the declared `fallback` when the sum does not fit (see
/// [`sub_or`] for why it is a parameter).
fn add_or(a: usize, b: usize, fallback: usize) -> usize {
    a.checked_add(b).unwrap_or(fallback)
}

impl Explorer {
    /// Build an explorer rooted at `root`, with the root expanded.
    #[must_use]
    pub fn new(root: PathBuf) -> Self {
        let mut e = Explorer {
            root: root.clone(),
            nodes: Vec::new(),
            selected: 0,
            top: 0,
            marked: std::collections::HashSet::new(),
            anchor: 0,
            expanded: std::collections::HashSet::new(),
            include_filter: String::new(),
            exclude_filter: String::new(),
            include: None,
            exclude: None,
            row_cap: DIR_ROW_CAP,
            scan_cap: DIR_SCAN_CAP,
            more: HashMap::new(),
        };
        e.expanded.insert(root);
        e.rebuild();
        e
    }

    /// Paths the next clipboard/delete operation acts on: the multi-selection
    /// if any, otherwise the single cursor row.
    #[must_use]
    pub fn selected_paths(&self) -> Vec<PathBuf> {
        if self.marked.is_empty() {
            self.selected_node()
                .map_or_default(|n| vec![n.path.clone()])
        } else {
            self.nodes
                .iter()
                .enumerate()
                .filter(|(i, n)| !self.more.contains_key(i) && self.marked.contains(&n.path))
                .map(|(_, n)| n.path.clone())
                .collect()
        }
    }

    /// Clear the multi-selection.
    pub fn clear_marks(&mut self) {
        self.marked.clear();
    }

    /// Extend the multi-selection one row up or down from the anchor.
    pub fn extend(&mut self, down: bool) {
        if self.marked.is_empty() {
            self.anchor = self.selected;
        }
        if down {
            self.down();
        } else {
            self.up();
        }
        let (lo, hi) = (
            self.anchor.min(self.selected),
            self.anchor.max(self.selected),
        );
        // Rebuilt from scratch each time so shrinking the range back toward the
        // anchor un-marks rows.
        self.marked.clear();
        for i in lo..=hi {
            if self.more.contains_key(&i) {
                continue; // a "more not shown" row stands for no path
            }
            if let Some(n) = self.nodes.get(i) {
                self.marked.insert(n.path.clone());
            }
        }
    }

    /// Adjust the scroll offset so the selection stays within a `height`-row
    /// viewport. Returns the first visible index.
    pub fn ensure_visible(&mut self, height: usize) -> usize {
        self.top =
            vix_list_state::ensure_visible(self.selected, self.top, height, self.nodes.len());
        self.top
    }

    /// Rebuild the flattened, visible node list from disk.
    pub fn rebuild(&mut self) {
        let mut nodes = Vec::new();
        let mut more = HashMap::new();
        let root = self.root.clone();
        self.walk(&root, 0, &mut nodes, &mut more);
        if self.selected >= nodes.len() {
            self.selected = sub_or(nodes.len(), 1, 0); // DOCK-F1: an empty tree selects row 0
        }
        self.nodes = nodes;
        self.more = more;
    }

    /// Set the most rows one directory shows (`rows`) and the most entries
    /// one listing reads (`scan`), then rebuild. The defaults are
    /// [`DIR_ROW_CAP`] and [`DIR_SCAN_CAP`]; tests set small ones.
    pub fn set_dir_caps(&mut self, rows: usize, scan: usize) {
        self.row_cap = rows;
        self.scan_cap = scan;
        self.rebuild();
    }

    /// What row `row` stands for when it is a "more not shown" row (a
    /// directory's entries past the row cap); `None` for an ordinary row.
    #[must_use]
    pub fn hidden_at(&self, row: usize) -> Option<Hidden> {
        self.more.get(&row).copied()
    }

    /// Set the include/exclude path-regex filters and rebuild. An empty string
    /// clears that side; an invalid regex is treated as no filter (so a
    /// half-typed pattern never hides everything).
    pub fn set_filter(&mut self, include: &str, exclude: &str) {
        self.include_filter = include.to_string();
        self.exclude_filter = exclude.to_string();
        // An invalid regex compiles to `None` (== no filter) on purpose: the
        // user is typing it live, and a half-typed pattern must not blank the tree.
        let compile = |p: &str| (!p.is_empty()).then(|| regex::Regex::new(p).ok()).flatten();
        self.include = compile(include);
        self.exclude = compile(exclude);
        self.rebuild();
    }

    /// Whether any include/exclude filter is active.
    #[must_use]
    pub fn has_filter(&self) -> bool {
        self.include.is_some() || self.exclude.is_some()
    }

    /// Whether a file at `path` passes the include/exclude filters, tested against
    /// its forward-slashed path relative to the root. Directories are never
    /// filtered (so the tree stays navigable).
    fn allows(&self, path: &Path) -> bool {
        if self.include.is_none() && self.exclude.is_none() {
            return true;
        }
        let rel = path
            .strip_prefix(&self.root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        if let Some(inc) = &self.include
            && !inc.is_match(&rel)
        {
            return false;
        }
        if let Some(exc) = &self.exclude
            && exc.is_match(&rel)
        {
            return false;
        }
        true
    }

    /// Depth-first append of `dir`'s visible entries to `out`, recursing only
    /// into expanded directories.
    ///
    /// At most `scan_cap` entries are read and, after sorting and filtering,
    /// `row_cap` shown; when any are left out a "more not shown" row (in
    /// `more`) follows the shown ones.
    fn walk(
        &self,
        dir: &Path,
        depth: usize,
        out: &mut Vec<Node>,
        more: &mut HashMap<usize, Hidden>,
    ) {
        // Through the authority slot (T710). Each entry is stat-ed once, while
        // listing, so the sort key below can't change mid-sort (an entry
        // created or removed mid-sort would otherwise answer differently for
        // the same element and panic the comparator).
        let Ok((mut entries, unread)) =
            vix_authority::current().read_dir_limited(dir, self.scan_cap)
        else {
            return;
        };
        // Directories first, then case-insensitive name.
        entries.sort_by_cached_key(|e| (!e.is_dir, e.name().to_string_lossy().to_lowercase()));
        let (mut shown, mut hidden) = (0usize, 0usize);
        for entry in entries {
            let name = entry.name().to_string_lossy().into_owned();
            let path = entry.path;
            if name.starts_with('.') {
                continue; // hide dotfiles
            }
            let is_dir = entry.is_dir;
            // The link itself, regardless of what it points at.
            let is_symlink = entry.kind == vix_authority::FileKind::Symlink;
            // Files must pass the include/exclude filters; directories are kept so
            // the tree stays navigable.
            if !is_dir && !self.allows(&path) {
                continue;
            }
            if shown >= self.row_cap {
                hidden = add_or(hidden, 1, usize::MAX); // DOCK-F3
                continue;
            }
            shown = add_or(shown, 1, usize::MAX); // DOCK-F3
            let expanded = is_dir && self.expanded.contains(&path);
            out.push(Node {
                path: path.clone(),
                name,
                depth,
                is_dir,
                is_symlink,
                expanded,
            });
            // DOCK-F2: a depth that cannot grow is not walked any deeper.
            if expanded && let Some(next) = depth.checked_add(1) {
                self.walk(&path, next, out, more);
            }
        }
        if hidden > 0 || unread {
            more.insert(
                out.len(),
                Hidden {
                    count: hidden,
                    at_least: unread,
                },
            );
            out.push(Node {
                path: dir.to_path_buf(),
                name: String::new(),
                depth,
                is_dir: false,
                is_symlink: false,
                expanded: false,
            });
        }
    }

    /// The highlighted node, if any. A "more not shown" row is no node: it
    /// stands for no file, so nothing opens, renames or deletes it.
    #[must_use]
    pub fn selected_node(&self) -> Option<&Node> {
        if self.more.contains_key(&self.selected) {
            return None;
        }
        self.nodes.get(self.selected)
    }

    /// The row of the ordinary node at `path` (never a "more not shown" row,
    /// which carries its directory's path).
    fn row_of(&self, path: &Path) -> Option<usize> {
        self.nodes
            .iter()
            .enumerate()
            .position(|(i, n)| n.path == path && !self.more.contains_key(&i))
    }

    /// Move the selection up one row.
    pub fn up(&mut self) {
        self.selected = vix_list_state::up(self.selected);
    }

    /// Move the selection down one row.
    pub fn down(&mut self) {
        self.selected = vix_list_state::down(self.selected, self.nodes.len());
    }

    /// Move the selection up by `n` rows.
    pub fn page_up(&mut self, n: usize) {
        self.selected = vix_list_state::page_up(self.selected, n);
    }

    /// Move the selection down by `n` rows.
    pub fn page_down(&mut self, n: usize) {
        self.selected = vix_list_state::page_down(self.selected, n, self.nodes.len());
    }

    /// Select the first row.
    pub fn first(&mut self) {
        self.selected = 0;
    }

    /// Select the last row.
    pub fn last(&mut self) {
        self.selected = sub_or(self.nodes.len(), 1, 0); // DOCK-F1: an empty tree selects row 0
    }

    /// Toggle expansion of the selected directory. Returns true if it acted on
    /// a directory.
    pub fn toggle_selected(&mut self) -> bool {
        let Some(node) = self.nodes.get(self.selected) else {
            return false;
        };
        if !node.is_dir {
            return false;
        }
        let path = node.path.clone();
        if self.expanded.contains(&path) {
            self.expanded.remove(&path);
        } else {
            self.expanded.insert(path);
        }
        self.rebuild();
        true
    }

    /// Left-arrow behavior: collapse the selected directory if it is expanded;
    /// otherwise move the selection to its parent directory. Never expands a
    /// directory. Returns true if it changed anything.
    pub fn collapse_or_parent(&mut self) -> bool {
        let Some(node) = self.nodes.get(self.selected) else {
            return false;
        };
        if self.more.contains_key(&self.selected) {
            // A "more not shown" row's parent is the directory it belongs to
            // (none for the root's own row).
            let Some(i) = self.row_of(&node.path) else {
                return false;
            };
            self.selected = i;
            return true;
        }
        let path = node.path.clone();
        if node.is_dir && self.expanded.contains(&path) {
            self.expanded.remove(&path);
            self.rebuild();
            return true;
        }
        if let Some(parent) = path.parent()
            && let Some(i) = self.row_of(parent)
        {
            self.selected = i;
            return true;
        }
        false
    }

    /// Expand every ancestor directory of `path` and select that row, so a file
    /// opened elsewhere is revealed in the tree.
    ///
    /// A path outside the root expands nothing and leaves the selection alone;
    /// a path hidden by a filter or dotfile rule, or past a directory's row
    /// cap, is not found, so is not selected.
    pub fn reveal(&mut self, path: &Path) {
        let mut cur = path.parent();
        while let Some(dir) = cur {
            if dir.starts_with(&self.root) || dir == self.root {
                self.expanded.insert(dir.to_path_buf());
            }
            // Stop at the root rather than walking up to `/`.
            if dir == self.root {
                break;
            }
            cur = dir.parent();
        }
        self.rebuild();
        if let Some(i) = self.row_of(path) {
            self.selected = i;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh, empty directory under the isolated test temp directory
    /// (never `$TMPDIR` itself).
    fn scratch(tag: &str) -> PathBuf {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = vix_fileops::user_dirs::temp_dir()
            .join(format!("vix-ld-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A directory holding `files` empty files `f0000`… and the
    /// directories `d1` and `d2` (`d2` holding `files` files too).
    fn crowded(tag: &str, files: usize) -> PathBuf {
        let dir = scratch(tag);
        for d in ["d1", "d2"] {
            std::fs::create_dir(dir.join(d)).unwrap();
        }
        for i in 0..files {
            std::fs::write(dir.join(format!("f{i:04}")), "").unwrap();
            std::fs::write(dir.join("d2").join(format!("g{i:04}")), "").unwrap();
        }
        dir
    }

    #[test]
    fn a_crowded_directory_shows_the_first_rows_in_order_and_one_more_row() {
        let dir = crowded("cap", 3_000);
        let mut e = Explorer::new(dir.clone());
        // Under the default caps every entry is shown.
        assert_eq!(e.nodes.len(), 3_002);
        assert!((0..e.nodes.len()).all(|i| e.hidden_at(i).is_none()));

        e.set_dir_caps(100, 10_000);
        assert_eq!(e.nodes.len(), 101, "100 rows and one more-row");
        let names: Vec<_> = e.nodes.iter().take(4).map(|n| n.name.as_str()).collect();
        assert_eq!(
            names,
            ["d1", "d2", "f0000", "f0001"],
            "dirs first, then by name"
        );
        assert_eq!(e.nodes.get(99).unwrap().name, "f0097");
        let last = e.nodes.len() - 1;
        assert_eq!(
            e.hidden_at(last),
            Some(Hidden {
                count: 2_902,
                at_least: false
            })
        );
        assert_eq!(e.nodes.get(last).unwrap().depth, 0);

        // A listing cut at the scan cap counts what it read, as a lower bound.
        e.set_dir_caps(100, 1_000);
        let last = e.nodes.len() - 1;
        assert_eq!(
            e.hidden_at(last),
            Some(Hidden {
                count: 900,
                at_least: true
            })
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_more_row_stands_for_no_file() {
        let dir = crowded("more-row", 50);
        let mut e = Explorer::new(dir.clone());
        e.set_dir_caps(10, 1_000);
        let root_more = e.nodes.len() - 1;
        assert!(e.hidden_at(root_more).is_some());

        // Selected, it is no node: nothing opens, renames or deletes it.
        e.last();
        assert_eq!(e.selected, root_more);
        assert!(e.selected_node().is_none());
        assert!(!e.toggle_selected());
        // The root's own more-row has no parent row.
        assert!(!e.collapse_or_parent());
        // A range over it marks only real rows, never the root directory.
        e.extend(false);
        assert!(!e.marked.contains(&dir));
        assert_eq!(e.selected_paths().len(), 1);
        e.clear_marks();

        // An expanded directory's more-row sits under it; Left goes back to it.
        e.reveal(&dir.join("d2").join("g0000"));
        let d2 = e.nodes.iter().position(|n| n.name == "d2").unwrap();
        let d2_more = d2 + 11;
        assert_eq!(
            e.hidden_at(d2_more),
            Some(Hidden {
                count: 40,
                at_least: false
            })
        );
        assert_eq!(e.nodes.get(d2_more).unwrap().depth, 1);
        e.selected = d2_more;
        assert!(e.collapse_or_parent());
        assert_eq!(e.selected, d2);
        // A file past the cap is not found by reveal.
        e.selected = 0;
        e.reveal(&dir.join("d2").join("g0049"));
        assert_eq!(e.selected, 0);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn include_exclude_filters_hide_files_but_keep_dirs() {
        let dir = scratch("filter");
        let sub = dir.join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(dir.join("a.rs"), "").unwrap();
        std::fs::write(dir.join("b.txt"), "").unwrap();

        let mut e = Explorer::new(dir.clone());
        let files = |e: &Explorer| e.nodes.iter().filter(|n| !n.is_dir).count();
        let dirs = |e: &Explorer| e.nodes.iter().filter(|n| n.is_dir).count();
        assert_eq!(files(&e), 2);
        assert_eq!(dirs(&e), 1, "the sub directory is shown");

        // Include only .rs files; the directory is still shown.
        e.set_filter(r"\.rs$", "");
        assert!(e.has_filter());
        assert_eq!(files(&e), 1);
        assert_eq!(dirs(&e), 1);

        // Exclude .txt instead.
        e.set_filter("", r"\.txt$");
        let names: Vec<_> = e
            .nodes
            .iter()
            .filter(|n| !n.is_dir)
            .map(|n| n.name.clone())
            .collect();
        assert_eq!(names, vec!["a.rs"]);

        // Clearing both restores everything.
        e.set_filter("", "");
        assert!(!e.has_filter());
        assert_eq!(files(&e), 2);

        // `reveal` expands ancestor dirs and selects nested files; `collapse_or_parent` walks back up.
        let nested = sub.join("deep.rs");
        std::fs::write(&nested, "").unwrap();
        e.reveal(&nested);
        assert_eq!(e.selected_paths(), vec![nested]);
        assert!(e.collapse_or_parent());
        assert_eq!(e.selected_paths(), vec![sub]);
        assert!(e.collapse_or_parent());
        e.reveal(std::path::Path::new("/definitely/outside/root"));

        std::fs::remove_dir_all(&dir).ok();
    }
}

//! The undo **tree**: every edit batch ever applied to a buffer, kept as nodes
//! in an arena so that editing after an undo adds a branch instead of
//! discarding the redo history.
//!
//! [`History`] only stores and navigates [`EditBatch`]es; it never touches the
//! text. The owning [`crate::editor::Editor`] applies (or inverts) the batch a
//! call returns. It is `serde`-serializable so the persistent-undo feature can
//! save it next to the file (the `vix-undo-store` crate), which is why the node
//! timestamp is `#[serde(default)]` for histories written before T638.
//!
//! Invariants: node `0` is the root and is never pruned; `current` always
//! indexes a live node; every live node's `parent`/`children` point at live
//! nodes. Pruning ([`History::new`]'s `max_items`) first removes off-path
//! leaves; once only the root-to-current path is left it drops the oldest
//! state after the root and re-parents its child onto the root, so the root
//! then stands for that dropped state's text (undo stops there) and the path
//! from the root to `current` still replays exactly. See
//! `crates/vix-editor-core/spec/index.md`.

use std::collections::HashSet;

use crate::code::EditBatch;

/// One state in the edit tree: the batch that produced it from its parent, plus
/// the tree links. The root (index 0) has no batch and no parent.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Node {
    /// The edit leading from the parent to this node (`None` for the root).
    batch: Option<EditBatch>,
    /// Arena index of the parent node (`None` for the root).
    parent: Option<usize>,
    /// Arena indices of child states, in creation order.
    children: Vec<usize>,
    /// Which child `redo` advances into (the most recently visited/created).
    active_child: Option<usize>,
    /// When the state was recorded, in Unix seconds (`0` when unknown: a
    /// history persisted before T638 has no times).
    #[serde(default)]
    at: u64,
}

/// The current time in Unix seconds (`0` if the clock is before 1970).
fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// A read-only view of one state in the undo tree, from [`History::nodes`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct UndoNode {
    /// The state's stable id (its creation order); the root is `0`.
    pub seq: usize,
    /// The parent state's `seq` (`None` for the root).
    pub parent: Option<usize>,
    /// The child states' `seq`s, in creation order.
    pub children: Vec<usize>,
    /// When the state was recorded, in Unix seconds (`0` when unknown).
    pub timestamp: u64,
}

/// A **tree** of undo states (an "undo tree", like Vim's undotree / Emacs
/// undo-tree). A new edit after an undo adds a *branch* instead of discarding the
/// redo history, so no state is ever lost; [`History::switch_branch`] chooses
/// which branch `redo` follows.
///
/// `undo`/`redo` behave exactly like a linear history in the common case: `redo`
/// follows the most-recently-active branch, so immediately after a fresh edit
/// there is nothing to redo (the new edit is the active branch's tip).
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct History {
    /// Arena of nodes; slots are tombstoned (`None`) when pruned. `nodes[0]` is
    /// the root (the buffer's initial state).
    nodes: Vec<Option<Node>>,
    /// Arena index of the current state.
    current: usize,
    /// Cap on the number of live nodes; off-path leaves are pruned first, and
    /// when the history is strictly linear the oldest state past the root is
    /// dropped so linear editing stays O(1) and bounded in memory.
    max_items: usize,
    /// Cached count of live (`Some`) slots in `nodes`; `0` means uncomputed
    /// (e.g. right after deserialization or `squash_since`).
    #[serde(skip)]
    live_count: usize,
    /// Whether any live node may have more than one child (`None` = unknown
    /// after deserialization, `Some(false)` = strictly linear fast path).
    #[serde(skip)]
    has_branches: Option<bool>,
    /// Every slot in `1..prune_floor` is a tombstone, so the leaf search in
    /// [`Self::prune`] starts here instead of rescanning every slot a long
    /// session ever pruned (`0` = not yet computed). Slots are never revived,
    /// so the floor only moves up.
    #[serde(skip)]
    prune_floor: usize,
}

impl History {
    /// Create an empty history (just the root state) keeping at most `max_items`
    /// live nodes (`0` means unlimited).
    ///
    /// # Examples
    ///
    /// ```
    /// use vix_editor_core::code::{Edit, EditBatch, EditKind};
    /// use vix_editor_core::history::History;
    ///
    /// let mut batch = EditBatch::new();
    /// batch.edits.push(Edit {
    ///     kind: EditKind::Insert { offset: 0, text: "hi".to_string() },
    /// });
    ///
    /// let mut history = History::new(100);
    /// assert!(history.undo().is_none()); // at the root there is nothing to undo
    /// history.push(batch);
    /// assert!(history.redo().is_none()); // a fresh edit is the tip
    /// assert!(history.undo().is_some());
    /// assert!(history.redo().is_some()); // the branch we left is the redo path
    /// ```
    #[must_use]
    pub fn new(max_items: usize) -> Self {
        let root = Node {
            batch: None,
            parent: None,
            children: Vec::new(),
            active_child: None,
            at: now_secs(),
        };
        Self {
            nodes: vec![Some(root)],
            current: 0,
            max_items,
            live_count: 1,
            has_branches: Some(false),
            prune_floor: 1,
        }
    }

    /// Record `batch` as a new state branching from the current one, and move to
    /// it. Existing sibling branches are kept (not discarded).
    pub fn push(&mut self, batch: EditBatch) {
        // Node ids are arena indices and slots are tombstoned, never reused,
        // so `seq` stays a stable id for the life of the history.
        let new = self.nodes.len();
        self.nodes.push(Some(Node {
            batch: Some(batch),
            parent: Some(self.current),
            children: Vec::new(),
            active_child: None,
            at: now_secs(),
        }));
        if self.live_count > 0 {
            self.live_count = self.live_count.saturating_add(1);
        }
        if let Some(cur) = self.node_mut(self.current) {
            cur.children.push(new);
            cur.active_child = Some(new);
            if cur.children.len() > 1 {
                self.has_branches = Some(true);
            }
        }
        self.current = new;
        self.prune();
    }

    /// Fold every state after `seq` on the path to the current state into
    /// one, so a single `undo` reverts them all and a single `redo`
    /// reapplies them: the Vi keymap's "a change is one undo unit" (T837),
    /// where `ciw` + the text typed in Insert mode arrive as several edits.
    /// The merged batch keeps the first state's `state_before` and the last
    /// one's `state_after`. Returns `true` when anything was merged; nothing
    /// changes (`false`) when `seq` is not an ancestor of the current state,
    /// fewer than two states follow it, or one of them other than the last
    /// already has another branch (folding it would lose that branch).
    pub fn squash_since(&mut self, seq: usize) -> bool {
        let Some(path) = self.path_to(self.current) else {
            return false;
        };
        let Some(at) = path.iter().position(|&s| s == seq) else {
            return false;
        };
        let chain = path.get(at.saturating_add(1)..).unwrap_or_default();
        let (Some(&first), Some(&last)) = (chain.first(), chain.last()) else {
            return false;
        };
        if chain.len() < 2 {
            return false;
        }
        let linear = chain.split_last().is_some_and(|(_, inner)| {
            inner
                .iter()
                .all(|&i| self.node(i).is_some_and(|n| n.children.len() == 1))
        });
        if !linear {
            return false;
        }
        let mut merged = EditBatch::new();
        let mut tail_children = Vec::new();
        let mut tail_active = None;
        let mut tail_at = 0;
        for &i in chain {
            let Some((node, batch)) = self.node(i).and_then(|n| n.batch.as_ref().map(|b| (n, b)))
            else {
                return false;
            };
            if merged.state_before.is_none() {
                merged.state_before = batch.state_before;
            }
            merged.edits.extend(batch.edits.iter().cloned());
            merged.state_after = batch.state_after;
            if i == last {
                tail_children.clone_from(&node.children);
                tail_active = node.active_child;
                tail_at = node.at;
            }
        }
        for &child in &tail_children {
            if let Some(c) = self.node_mut(child) {
                c.parent = Some(first);
            }
        }
        if let Some(head) = self.node_mut(first) {
            head.batch = Some(merged);
            head.children = tail_children;
            head.active_child = tail_active;
            head.at = tail_at;
        }
        for &i in chain.get(1..).unwrap_or_default() {
            #[expect(
                clippy::indexing_slicing,
                reason = "every index in chain was just verified live via self.node(i)"
            )]
            {
                self.nodes[i] = None;
            }
        }
        self.current = first;
        self.live_count = 0;
        true
    }

    /// The live state at `i`, if there is one.
    fn node(&self, i: usize) -> Option<&Node> {
        self.nodes.get(i).and_then(Option::as_ref)
    }

    /// The live state at `i`, to change, if there is one.
    fn node_mut(&mut self, i: usize) -> Option<&mut Node> {
        self.nodes.get_mut(i).and_then(Option::as_mut)
    }

    /// Step back to the parent state, returning the batch to invert (or `None` at
    /// the root). The branch just left becomes the parent's active redo branch.
    pub fn undo(&mut self) -> Option<EditBatch> {
        // `?` on the root (no parent/batch) makes undo-at-root a clean `None`.
        let node = self.node(self.current)?;
        let parent = node.parent?;
        let batch = node.batch.clone()?;
        let left = self.current;
        if let Some(p) = self.node_mut(parent) {
            p.active_child = Some(left);
        }
        self.current = parent;
        Some(batch)
    }

    /// Step forward into the active child branch, returning the batch to apply (or
    /// `None` if the current state is a tip).
    pub fn redo(&mut self) -> Option<EditBatch> {
        let active = self.node(self.current)?.active_child?;
        let batch = self.node(active)?.batch.clone()?;
        self.current = active;
        Some(batch)
    }

    /// Cycle which child branch `redo` will follow from the current state. Returns
    /// `true` when the current state has more than one branch to choose between.
    pub fn switch_branch(&mut self) -> bool {
        let Some(node) = self.node_mut(self.current) else {
            return false;
        };
        if node.children.len() < 2 {
            return false;
        }
        // With no explicit active child, start the cycle from the first one.
        let pos = node
            .active_child
            .and_then(|active| node.children.iter().position(|&c| c == active))
            .unwrap_or(0);
        // After the last branch comes the first.
        let next_pos = pos
            .checked_add(1)
            .filter(|p| *p < node.children.len())
            .unwrap_or(0);
        #[expect(
            clippy::indexing_slicing,
            reason = "children.len() >= 2 and next_pos < children.len()"
        )]
        {
            node.active_child = Some(node.children[next_pos]);
        }
        true
    }

    /// Every live state, in creation (`seq`) order. Pruned states are left
    /// out, so `seq`s can have gaps.
    #[must_use]
    pub fn nodes(&self) -> Vec<UndoNode> {
        self.nodes
            .iter()
            .enumerate()
            .filter_map(|(seq, n)| {
                n.as_ref().map(|n| UndoNode {
                    seq,
                    parent: n.parent,
                    children: n.children.clone(),
                    timestamp: n.at,
                })
            })
            .collect()
    }

    /// The current state's `seq`.
    #[must_use]
    pub const fn current(&self) -> usize {
        self.current
    }

    /// The states from the root down to `seq` (both included), or `None` when
    /// `seq` is not a live state.
    #[must_use]
    pub fn path_to(&self, seq: usize) -> Option<Vec<usize>> {
        let mut path = Vec::new();
        let mut cur = Some(seq);
        while let Some(i) = cur {
            let node = self.nodes.get(i)?.as_ref()?;
            path.push(i);
            cur = node.parent;
        }
        path.reverse();
        Some(path)
    }

    /// Make `child` the branch `redo` follows from the current state. Returns
    /// `false` (and changes nothing) when `child` is not a child of the
    /// current state.
    pub fn select_redo_branch(&mut self, child: usize) -> bool {
        let Some(node) = self.node_mut(self.current) else {
            return false;
        };
        if !node.children.contains(&child) {
            return false;
        }
        node.active_child = Some(child);
        true
    }

    /// The set of nodes on the path from the root to the current state (never
    /// pruned: pruning them would make undo lose the way back to the root).
    fn protected(&self) -> HashSet<usize> {
        let mut set = HashSet::new();
        let mut cur = Some(self.current);
        while let Some(i) = cur {
            set.insert(i);
            cur = self.node(i).and_then(|n| n.parent);
        }
        set
    }

    /// Drop the oldest off-path leaf states (or, when strictly linear, the
    /// oldest state right after the root) until the live count is within
    /// `max_items` (a no-op when `max_items` is 0 or already within bounds).
    fn prune(&mut self) {
        if self.max_items == 0 {
            return;
        }
        if self.live_count == 0 {
            self.live_count = self.nodes.iter().filter(|n| n.is_some()).count();
        }
        while self.live_count > self.max_items {
            // Fast path: when no branches exist, drop the single oldest child
            // of the root (`0 -> oldest -> next` becomes `0 -> next`) in O(1)
            // without scanning the arena or allocating a `HashSet`.
            if self.has_branches == Some(false) {
                if !self.prune_linear_stem() {
                    return;
                }
                continue;
            }
            let protected = self.protected();
            self.raise_prune_floor();
            // Lowest index == oldest. Only leaves go, so no node is ever
            // orphaned and the tree stays connected. The root (index 0) is on
            // the protected path, so starting past it skips nothing.
            let victim = self
                .nodes
                .iter()
                .enumerate()
                .skip(self.prune_floor)
                .find_map(|(i, n)| {
                    n.as_ref()
                        .filter(|nd| nd.children.is_empty() && !protected.contains(&i))
                        .map(|_| i)
                });
            let Some(v) = victim else {
                // Every remaining live node is on the root-to-current path:
                // the history is now strictly linear, so trim the oldest stem
                // after the root instead of growing without bound.
                self.has_branches = Some(false);
                if !self.prune_linear_stem() {
                    return;
                }
                continue;
            };
            if let Some(parent) = self.node(v).and_then(|n| n.parent)
                && let Some(p) = self.node_mut(parent)
            {
                p.children.retain(|&c| c != v);
                // Keep `active_child` pointing at a live node.
                if p.active_child == Some(v) {
                    p.active_child = p.children.last().copied();
                }
            }
            #[expect(
                clippy::indexing_slicing,
                reason = "v was yielded by self.nodes.iter().enumerate()"
            )]
            {
                self.nodes[v] = None;
            }
            self.live_count = self.live_count.saturating_sub(1);
        }
    }

    /// Move [`Self::prune_floor`] past the tombstones just above it.
    fn raise_prune_floor(&mut self) {
        let mut floor = self.prune_floor.max(1);
        while self.nodes.get(floor).is_some_and(Option::is_none) {
            floor = floor.saturating_add(1);
        }
        self.prune_floor = floor;
    }

    /// Rebase a strictly linear root stem `0 -> oldest -> next` to `0 -> next`,
    /// freeing `oldest` in O(1). The root now stands for the state `oldest`
    /// produced, so it takes over `oldest`'s timestamp. Returns `false` if
    /// the root has no prunable linear child (e.g. `max_items < 2` or
    /// `oldest == current`).
    fn prune_linear_stem(&mut self) -> bool {
        let Some(oldest) = self
            .node(0)
            .filter(|root| root.children.len() == 1)
            .and_then(|root| root.children.first().copied())
        else {
            return false;
        };
        if oldest == self.current {
            return false;
        }
        let Some((next, oldest_at)) = self
            .node(oldest)
            .filter(|nd| nd.children.len() == 1)
            .and_then(|nd| nd.children.first().map(|&c| (c, nd.at)))
        else {
            return false;
        };
        if let Some(root) = self.node_mut(0) {
            root.children.clear();
            root.children.push(next);
            root.active_child = Some(next);
            root.at = oldest_at;
        }
        if let Some(nd) = self.node_mut(next) {
            nd.parent = Some(0);
        }
        #[expect(
            clippy::indexing_slicing,
            reason = "oldest was validated as a live node via self.node(oldest)"
        )]
        {
            self.nodes[oldest] = None;
        }
        self.live_count = self.live_count.saturating_sub(1);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::History;
    use crate::code::{Edit, EditBatch, EditKind};

    fn batch(text: &str) -> EditBatch {
        let mut b = EditBatch::new();
        b.edits.push(Edit {
            kind: EditKind::Insert {
                offset: 0,
                text: text.to_string(),
            },
        });
        b
    }

    fn first_text(b: &EditBatch) -> String {
        match &b.edits[0].kind {
            EditKind::Insert { text, .. } | EditKind::Remove { text, .. } => text.clone(),
        }
    }

    #[test]
    fn squash_since_folds_the_states_after_seq_into_one_undo_step() {
        let mut h = History::new(100);
        h.push(batch("a")); // 1: stays its own step
        let start = h.current();
        h.push(batch("b")); // 2
        h.push(batch("c")); // 3
        h.push(batch("d")); // 4
        assert!(h.squash_since(start));
        assert_eq!(h.current(), 2, "the first folded state survives");
        let undone = h.undo().expect("one merged step");
        let texts: Vec<String> = undone
            .edits
            .iter()
            .map(|e| match &e.kind {
                EditKind::Insert { text, .. } | EditKind::Remove { text, .. } => text.clone(),
            })
            .collect();
        assert_eq!(texts, vec!["b", "c", "d"], "edits kept in order");
        assert_eq!(h.current(), start);
        assert_eq!(
            h.redo().map(|b| b.edits.len()),
            Some(3),
            "redo reapplies all"
        );
        h.undo();
        assert_eq!(h.undo().map(|b| first_text(&b)), Some("a".into()));
        let seqs: Vec<usize> = h.nodes().iter().map(|n| n.seq).collect();
        assert_eq!(seqs, vec![0, 1, 2], "the folded states are gone");
    }

    #[test]
    fn squash_since_refuses_one_state_a_non_ancestor_or_a_branch() {
        let mut h = History::new(100);
        h.push(batch("a")); // 1
        assert!(!h.squash_since(0), "a single state has nothing to fold");
        assert!(!h.squash_since(9), "not on the path");
        h.push(batch("b")); // 2
        h.undo();
        h.push(batch("c")); // 3: state 1 now has two branches
        h.push(batch("d")); // 4
        assert!(!h.squash_since(0), "folding state 1 would lose branch 2");
        assert!(h.squash_since(1), "states 3 and 4 fold");
        assert_eq!(h.nodes().len(), 4);
    }

    #[test]
    fn linear_undo_redo_round_trips() {
        let mut h = History::new(100);
        h.push(batch("a"));
        h.push(batch("b"));
        assert_eq!(
            h.redo().map(|b| first_text(&b)),
            None,
            "at the tip, nothing to redo"
        );
        assert_eq!(h.undo().map(|b| first_text(&b)), Some("b".into()));
        assert_eq!(h.undo().map(|b| first_text(&b)), Some("a".into()));
        assert_eq!(h.undo().map(|b| first_text(&b)), None, "at the root");
        assert_eq!(h.redo().map(|b| first_text(&b)), Some("a".into()));
        assert_eq!(h.redo().map(|b| first_text(&b)), Some("b".into()));
    }

    #[test]
    fn editing_after_undo_keeps_the_other_branch() {
        let mut h = History::new(100);
        h.push(batch("a")); // root -> a
        h.undo(); // back to root
        h.push(batch("b")); // root now has children [a, b], active = b
        // Right after the new edit, redo follows the active (b) branch: nothing.
        assert_eq!(h.redo().map(|b| first_text(&b)), None);
        // Undo back to the branch point and switch branches to reach "a".
        assert_eq!(h.undo().map(|b| first_text(&b)), Some("b".into()));
        assert!(h.switch_branch(), "two branches at the root");
        assert_eq!(
            h.redo().map(|b| first_text(&b)),
            Some("a".into()),
            "the old branch survived"
        );
    }

    #[test]
    fn nodes_report_the_tree_shape() {
        let mut h = History::new(100);
        h.push(batch("a")); // 1
        h.push(batch("b")); // 2
        h.undo();
        h.push(batch("c")); // 3, a sibling of 2
        let nodes = h.nodes();
        assert_eq!(nodes.len(), 4);
        assert_eq!(nodes[0].parent, None);
        assert_eq!(nodes[1].children, vec![2, 3]);
        assert_eq!(nodes[3].parent, Some(1));
        assert!(nodes.iter().all(|n| n.timestamp > 0), "times are recorded");
        assert_eq!(h.current(), 3);
        assert_eq!(h.path_to(2), Some(vec![0, 1, 2]));
        assert_eq!(h.path_to(9), None);
    }

    #[test]
    fn select_redo_branch_only_accepts_a_child() {
        let mut h = History::new(100);
        h.push(batch("a")); // 1
        h.undo();
        h.push(batch("b")); // 2
        h.undo();
        assert!(!h.select_redo_branch(5));
        assert!(h.select_redo_branch(1));
        assert_eq!(h.redo().map(|b| first_text(&b)), Some("a".into()));
    }

    #[test]
    fn a_history_without_times_still_loads() {
        let mut h = History::new(100);
        h.push(batch("a"));
        let mut json: serde_json::Value = serde_json::to_value(&h).unwrap();
        for n in json["nodes"].as_array_mut().unwrap() {
            n.as_object_mut().unwrap().remove("at");
        }
        let back: History = serde_json::from_value(json).unwrap();
        assert!(back.nodes().iter().all(|n| n.timestamp == 0));
    }

    #[test]
    fn prune_keeps_the_current_path() {
        // Cap of 2 live nodes: a long linear chain keeps the most recent states
        // and actually bounds live memory to `max_items`.
        let mut h = History::new(2);
        for c in ["a", "b", "c", "d"] {
            h.push(batch(c));
        }
        assert_eq!(
            h.nodes().len(),
            2,
            "linear history stays capped at max_items"
        );
        // The most recent edit still undoes cleanly without panicking.
        assert_eq!(h.undo().map(|b| first_text(&b)), Some("d".into()));
        assert!(h.undo().is_none(), "older edits past the cap were pruned");
    }

    #[test]
    fn linear_history_bounds_live_nodes_at_scale() {
        let mut h = History::new(100);
        for i in 0..5_000 {
            h.push(batch(&format!("e{i}")));
        }
        assert_eq!(h.nodes().len(), 100);
        assert_eq!(h.undo().map(|b| first_text(&b)), Some("e4999".into()));
    }

    #[test]
    fn pruning_drops_the_oldest_off_path_leaf_and_repairs_the_parent() {
        // Cap of 3 live states. Chain 0 -> 1 -> 2, then step back to the root
        // and branch to 3: four states, so the oldest off-path leaf (2) goes.
        let mut h = History::new(3);
        h.push(batch("a")); // 1
        h.push(batch("b")); // 2
        h.undo();
        h.undo();
        h.push(batch("c")); // 3, root's active branch
        let seqs: Vec<usize> = h.nodes().iter().map(|n| n.seq).collect();
        assert_eq!(seqs, vec![0, 1, 3], "state 2 was pruned, leaving a gap");
        let nodes = h.nodes();
        assert!(nodes[1].children.is_empty(), "its parent forgot it");
        assert_eq!(nodes[0].children, vec![1, 3]);
        assert_eq!(h.path_to(2), None, "a pruned state is not live");
        // Walking the surviving history still works.
        assert_eq!(h.undo().map(|b| first_text(&b)), Some("c".into()));
        assert_eq!(h.redo().map(|b| first_text(&b)), Some("c".into()));
    }

    #[test]
    fn pruning_repoints_an_active_branch_at_a_live_node() {
        // The root's active branch is the pruned leaf's chain: after the prune
        // the parent's active child must not dangle.
        let mut h = History::new(2);
        h.push(batch("a")); // 1
        h.undo();
        h.push(batch("b")); // 2 (current), root children [1, 2]
        // 3 states > cap 2: leaf 1 is the oldest off-path leaf and goes.
        assert_eq!(
            h.nodes().iter().map(|n| n.seq).collect::<Vec<_>>(),
            vec![0, 2]
        );
        h.undo();
        assert_eq!(h.redo().map(|b| first_text(&b)), Some("b".into()));
    }

    #[test]
    fn a_zero_cap_never_prunes_and_branch_switching_needs_two_branches() {
        let mut h = History::new(0);
        for c in ["a", "b", "c", "d", "e"] {
            h.push(batch(c));
        }
        assert_eq!(h.nodes().len(), 6);
        assert!(!h.switch_branch(), "a tip has no branches");
        h.undo();
        assert!(!h.switch_branch(), "one child is not a choice");
        assert!(!h.select_redo_branch(99));
    }

    #[test]
    fn linear_stem_pruning_preserves_undo_redo_and_jump_to() {
        let mut h = History::new(4);
        for i in 0..10 {
            h.push(batch(&format!("e{i}")));
        }
        assert!(h.nodes().len() <= 5);
        // Undo all the way to the rebased root, then redo back to tip.
        let mut undone = 0usize;
        while h.undo().is_some() {
            undone += 1;
        }
        assert!(undone >= 3);
        let mut redone = 0usize;
        while h.redo().is_some() {
            redone += 1;
        }
        assert_eq!(redone, undone);
        // `path_to` a non-existent or pruned seq returns None.
        assert!(h.path_to(999_999).is_none());
        let root_seq = h.nodes()[0].seq;
        assert!(h.path_to(root_seq).is_some());

        // Branching once then continuing linearly prunes the side branch first,
        // then flips `has_branches` back to `Some(false)` and trims the linear stem.
        let mut branched = History::new(4);
        branched.push(batch("b1"));
        branched.push(batch("side"));
        branched.undo();
        for i in 0..8 {
            branched.push(batch(&format!("main{i}")));
        }
        assert!(branched.nodes().len() <= 5);

        // `squash_since` when `last` has a child re-parents that child to `first`.
        let mut sq = History::new(10);
        sq.push(batch("a")); // 1
        sq.push(batch("b")); // 2
        sq.push(batch("c")); // 3
        sq.undo(); // current = 2, which has child 3
        assert!(sq.squash_since(0));
        assert_eq!(sq.current(), 1);
        assert_eq!(sq.redo().map(|b| first_text(&b)), Some("c".into()));

        // `prune_linear_stem` refuses when current is root's only child or root has 2 children.
        let mut one = History::new(10);
        assert!(!one.prune_linear_stem());
        one.push(batch("only"));
        assert!(!one.prune_linear_stem());
        one.undo();
        assert!(!one.prune_linear_stem());
        one.push(batch("alt"));
        assert!(!one.prune_linear_stem());

        // `max_items = 1`: linear fast-path hits `!prune_linear_stem()`, and
        // branched-then-pruned falls through to linear stem trim and stops safely.
        let mut tiny_linear = History::new(1);
        tiny_linear.push(batch("a"));
        tiny_linear.push(batch("b"));
        assert_eq!(tiny_linear.nodes().len(), 2);

        let mut tiny_branch = History::new(1);
        tiny_branch.push(batch("a"));
        tiny_branch.undo();
        tiny_branch.push(batch("b"));
        assert_eq!(tiny_branch.nodes().len(), 2);
    }

    #[test]
    fn l4_defensive_corrupt_index_paths() {
        // Out-of-range `current` exercises `None` guards on push/squash/switch/select.
        let mut h = History::new(10);
        h.current = 999;
        assert!(!h.squash_since(0));
        assert!(!h.switch_branch());
        assert!(!h.select_redo_branch(1));
        h.push(batch("after-corrupt"));
        assert_eq!(h.current(), 1);

        // `undo` when the parent slot was cleared still moves `current` back safely.
        let mut u = History::new(10);
        u.push(batch("x"));
        u.nodes[0] = None;
        assert!(u.undo().is_some());

        // `squash_since` returns false if a node in the chain lacks a batch.
        let mut nb = History::new(10);
        nb.push(batch("a"));
        nb.push(batch("b"));
        nb.nodes[2].as_mut().unwrap().batch = None;
        assert!(!nb.squash_since(0));

        // `squash_since` skips missing child slots when reparenting `tail_children`.
        let mut ghost = History::new(10);
        ghost.push(batch("a"));
        ghost.push(batch("b"));
        ghost.nodes[2].as_mut().unwrap().children.push(999);
        assert!(ghost.squash_since(0));
    }

    #[test]
    fn stem_pruning_moves_the_root_timestamp_to_the_dropped_state() {
        let mut h = History::new(2);
        h.push(batch("a")); // 1
        // Make the pruned state's time distinct from the root's.
        if let Some(n) = h.node_mut(1) {
            n.at = 42;
        }
        h.push(batch("b")); // 2: drops 1, root now stands for state 1
        let nodes = h.nodes();
        assert_eq!(nodes.len(), 2);
        assert_eq!(nodes[0].seq, 0);
        assert_eq!(nodes[0].timestamp, 42, "the root is now state 1's text");
        assert_eq!(nodes[0].children, vec![2]);
        assert_eq!(nodes[1].parent, Some(0));
        assert_eq!(h.path_to(2), Some(vec![0, 2]));
    }

    #[test]
    fn a_capped_history_survives_serde_and_keeps_its_cap() {
        // Persistent undo (vix-undo-store) serializes the history after the
        // root moved; the skipped caches must be rebuilt on load so the cap
        // keeps holding and the tree stays walkable.
        let mut h = History::new(3);
        for i in 0..6 {
            h.push(batch(&format!("e{i}")));
        }
        assert_eq!(h.nodes().len(), 3);
        let json = serde_json::to_string(&h).unwrap();
        let mut back: History = serde_json::from_str(&json).unwrap();
        assert_eq!(back.nodes(), h.nodes());
        assert_eq!(back.current(), h.current());
        for i in 6..10 {
            back.push(batch(&format!("e{i}")));
        }
        assert_eq!(back.nodes().len(), 3, "the cap holds after a reload");
        assert_eq!(back.undo().map(|b| first_text(&b)), Some("e9".into()));
        assert_eq!(back.undo().map(|b| first_text(&b)), Some("e8".into()));
        assert!(back.undo().is_none(), "the rebased root is the floor");
        assert_eq!(back.redo().map(|b| first_text(&b)), Some("e8".into()));
    }

    #[test]
    fn branchy_pruning_skips_the_tombstones_below_the_floor() {
        // Undo before every other push, so pruning has to look for a leaf.
        let mut h = History::new(50);
        for i in 0..5_000 {
            if i % 2 == 1 {
                h.undo();
            }
            h.push(batch("x"));
        }
        assert_eq!(h.nodes().len(), 50);
        // Everything below the floor is pruned, and the floor has moved well
        // past the start of the arena.
        assert!(h.prune_floor > 1_000, "floor {}", h.prune_floor);
        assert!(h.nodes[1..h.prune_floor].iter().all(Option::is_none));
        // The current state still replays from the root.
        let path = h.path_to(h.current).unwrap();
        assert_eq!(path.first(), Some(&0));
        assert_eq!(path.last(), Some(&h.current));
    }
}

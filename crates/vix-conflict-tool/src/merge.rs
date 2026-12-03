//! The three-pane merge editor's model (T937): a three-way merge of a
//! conflicted file's base, yours and theirs into chunks, one decision per
//! changed chunk, and the result text those decisions make.
//!
//! [`merge3`] diffs the base against each side (the `similar` crate's
//! Myers diff, by line) and walks the two lists of hunks in base order.
//! Hunks from the two sides whose base ranges overlap or touch form one
//! group: a group only one side changed is non-conflicting, a group both
//! sides changed the same way is non-conflicting too, and anything else is a
//! conflict. The lines between groups are stable (the same in all three).
//! [`from_markers`] builds the same chunks from a file's conflict markers
//! when the index has no stages to read (no base then).
//!
//! [`MergeEditor`] holds the chunks, a [`Choice`] per changed chunk, the
//! highlighted change and whether the base pane shows. The host draws
//! [`MergeEditor::pane_lines`] for each [`Pane`] and writes
//! [`MergeEditor::result`] to the file.
//!
//! Spec: `crates/vix-conflict-tool/spec/index.md` § Merge editor.

use std::ops::Range;

/// What a chunk of the merge is: which sides changed it from the base.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum Kind {
    /// The same in base, yours and theirs.
    Stable,
    /// Only yours changed it.
    Yours,
    /// Only theirs changed it.
    Theirs,
    /// Both changed it, the same way.
    Same,
    /// Both changed it, differently.
    Conflict,
}

/// One chunk of a three-way merge: the text each version has for it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Chunk {
    /// Which sides changed this chunk.
    pub kind: Kind,
    /// The base (common ancestor) text, with line endings.
    pub base: String,
    /// Your (current, `HEAD`) text.
    pub ours: String,
    /// Their (incoming) text.
    pub theirs: String,
}

impl Chunk {
    /// Whether this chunk is a change (not stable).
    #[must_use]
    pub fn is_change(&self) -> bool {
        self.kind != Kind::Stable
    }
}

/// The decision taken for one changed chunk.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum Choice {
    /// Accept the left pane: their text.
    Theirs,
    /// Accept the right pane: your text.
    Yours,
    /// Accept both, yours first (as `git.conflict_both`).
    Both,
    /// Ignore both changes: keep the base text.
    Base,
}

/// A pane of the merge editor, left to right.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum Pane {
    /// Their version (left).
    Theirs,
    /// The common ancestor (shown on demand).
    Base,
    /// The result being built (middle).
    Result,
    /// Your version (right).
    Yours,
}

/// One drawn line of a pane.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct PaneLine {
    /// The line's text, without its line ending.
    pub text: String,
    /// The index of the changed chunk this line belongs to; `None` on a
    /// stable line.
    pub chunk: Option<usize>,
    /// A stand-in line for a change that has no lines on this side (a
    /// deletion), so the change still shows and can be highlighted.
    pub placeholder: bool,
}

/// How a changed chunk stands, for the host to color it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum State {
    /// A stable chunk.
    Stable,
    /// A conflict with no decision yet.
    Conflict,
    /// A non-conflicting change not applied yet.
    Pending,
    /// A change with a decision.
    Resolved,
}

/// The marker lines an undecided conflict is written back with.
const OURS_MARKER: &str = "<<<<<<< yours\n";
/// The separator between the two sides.
const SEP_MARKER: &str = "=======\n";
/// The end marker.
const THEIRS_MARKER: &str = ">>>>>>> theirs\n";

/// Which side a hunk comes from.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    /// base → yours.
    Ours,
    /// base → theirs.
    Theirs,
}

/// A changed range: `old` in the base, `new` in the side.
struct Hunk {
    /// The side it comes from.
    side: Side,
    /// Its base lines.
    old: Range<usize>,
    /// Its side lines.
    new: Range<usize>,
}

/// The lines of `text`, each with its ending.
fn lines(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

/// The non-equal hunks of a line diff from `base` to `other`.
fn hunks(base: &[&str], other: &[&str], side: Side) -> Vec<Hunk> {
    similar::capture_diff_slices(similar::Algorithm::Myers, base, other)
        .iter()
        .map(similar::DiffOp::as_tag_tuple)
        .filter(|(tag, _, _)| *tag != similar::DiffTag::Equal)
        .map(|(_, old, new)| Hunk { side, old, new })
        .collect()
}

/// The text of `range` in `lines`, or `None` when it is out of bounds.
fn join(lines: &[&str], range: Range<usize>) -> Option<String> {
    lines.get(range).map(<[&str]>::concat)
}

/// Where one side stands while the groups are walked: the base line and
/// the side's own line just after the last hunk of that side.
#[derive(Clone, Copy, Default)]
struct Cursor {
    /// Base position after the side's last hunk.
    base: usize,
    /// Side position after that hunk.
    side: usize,
}

impl Cursor {
    /// The side's lines for the base range `start..end`, given the side's
    /// hunks inside it; moves the cursor past them. Between hunks a side
    /// equals the base, so a position maps by its distance from the cursor.
    fn range<'a>(
        &mut self,
        start: usize,
        end: usize,
        group: impl Iterator<Item = &'a Hunk>,
    ) -> Option<Range<usize>> {
        let from = self.side.checked_add(start.checked_sub(self.base)?)?;
        for h in group {
            self.base = h.old.end;
            self.side = h.new.end;
        }
        let to = self.side.checked_add(end.checked_sub(self.base)?)?;
        Some(from..to)
    }
}

/// Three-way merge `ours` and `theirs` against their common `base`, by
/// line, into chunks in file order. Hunks of the two sides whose base
/// ranges overlap or touch are one change (as git groups them).
///
/// # Examples
///
/// ```
/// use vix_conflict_tool::merge::{merge3, Kind};
/// let chunks = merge3("a\nb\nc\n", "A\nb\nc\n", "a\nb\nC\n");
/// let kinds: Vec<Kind> = chunks.iter().map(|c| c.kind).collect();
/// assert_eq!(kinds, [Kind::Yours, Kind::Stable, Kind::Theirs]);
/// ```
#[must_use]
pub fn merge3(base: &str, ours: &str, theirs: &str) -> Vec<Chunk> {
    merge3_checked(base, ours, theirs).unwrap_or_else(|| {
        // MERGE-F1: a range that did not map is one conflict of the whole file.
        vec![Chunk {
            kind: Kind::Conflict,
            base: base.to_string(),
            ours: ours.to_string(),
            theirs: theirs.to_string(),
        }]
    })
}

/// [`merge3`], `None` when a computed range does not fit the texts.
fn merge3_checked(base: &str, ours: &str, theirs: &str) -> Option<Vec<Chunk>> {
    let (b, o, t) = (lines(base), lines(ours), lines(theirs));
    let mut all = hunks(&b, &o, Side::Ours);
    all.extend(hunks(&b, &t, Side::Theirs));
    all.sort_by_key(|h| (h.old.start, h.old.end));
    let mut chunks = Vec::new();
    let (mut done, mut co, mut ct) = (0usize, Cursor::default(), Cursor::default());
    let mut iter = all.into_iter().peekable();
    while let Some(first) = iter.next() {
        let start = first.old.start;
        let mut end = first.old.end;
        let mut group = vec![first];
        while let Some(h) = iter.next_if(|h| h.old.start <= end) {
            end = end.max(h.old.end);
            group.push(h);
        }
        push_stable(&mut chunks, join(&b, done..start)?);
        let or = co.range(start, end, group.iter().filter(|h| h.side == Side::Ours))?;
        let tr = ct.range(start, end, group.iter().filter(|h| h.side == Side::Theirs))?;
        let yours = group.iter().any(|h| h.side == Side::Ours);
        let their = group.iter().any(|h| h.side == Side::Theirs);
        let chunk = Chunk {
            kind: Kind::Stable,
            base: join(&b, start..end)?,
            ours: join(&o, or)?,
            theirs: join(&t, tr)?,
        };
        let kind = match (yours, their) {
            (true, false) => Kind::Yours,
            (false, true) => Kind::Theirs,
            _ if chunk.ours == chunk.theirs => Kind::Same,
            _ => Kind::Conflict,
        };
        chunks.push(Chunk { kind, ..chunk });
        done = end;
    }
    push_stable(&mut chunks, join(&b, done..b.len())?);
    Some(chunks)
}

/// Append a stable chunk of `text`, unless it is empty.
fn push_stable(chunks: &mut Vec<Chunk>, text: String) {
    if !text.is_empty() {
        chunks.push(Chunk {
            kind: Kind::Stable,
            base: text.clone(),
            ours: text.clone(),
            theirs: text,
        });
    }
}

/// The chunks of a file that holds conflict markers, for when the index has
/// no stages (the file was not left by a merge git still knows about): each
/// marker block is a conflict with an empty base, the text between blocks
/// is stable. Empty when the file has no complete block.
#[must_use]
pub fn from_markers(text: &str) -> Vec<Chunk> {
    let all = crate::find_all(text);
    if all.is_empty() {
        return Vec::new();
    }
    let l = lines(text);
    let mut chunks = Vec::new();
    let mut done = 0usize;
    for c in all {
        push_stable(&mut chunks, join(&l, done..c.start).unwrap_or_default());
        chunks.push(Chunk {
            kind: Kind::Conflict,
            base: String::new(),
            ours: c.ours,
            theirs: c.theirs,
        });
        done = c.end;
    }
    push_stable(&mut chunks, join(&l, done..l.len()).unwrap_or_default());
    chunks
}

/// `text` with a line ending added when it has text but no final one, so
/// the next part starts on its own line.
fn ended(text: &str) -> String {
    if text.is_empty() || text.ends_with('\n') {
        text.to_string()
    } else {
        format!("{text}\n")
    }
}

/// The merge editor's state: the chunks, a decision per changed chunk, the
/// highlighted change and the base pane's visibility.
#[derive(Clone, Debug)]
pub struct MergeEditor {
    /// The file, relative to the workspace root.
    pub path: String,
    /// The merge, in file order.
    pub chunks: Vec<Chunk>,
    /// The decision per chunk (always `None` on a stable one).
    pub choices: Vec<Option<Choice>>,
    /// The highlighted changed chunk; `None` when there is no change.
    pub selected: Option<usize>,
    /// Whether the base pane is shown.
    pub show_base: bool,
    /// Whether a real base was read (false for [`from_markers`]).
    pub has_base: bool,
}

impl MergeEditor {
    /// An editor over `chunks` for `path`, highlighting the first conflict
    /// (or the first change when nothing conflicts).
    #[must_use]
    pub fn new(path: String, chunks: Vec<Chunk>, has_base: bool) -> Self {
        let choices = vec![None; chunks.len()];
        let selected = chunks
            .iter()
            .position(|c| c.kind == Kind::Conflict)
            .or_else(|| chunks.iter().position(Chunk::is_change));
        MergeEditor {
            path,
            chunks,
            choices,
            selected,
            show_base: false,
            has_base,
        }
    }

    /// The indexes of the changed chunks, in file order.
    fn changes(&self) -> impl DoubleEndedIterator<Item = usize> + '_ {
        self.chunks
            .iter()
            .enumerate()
            .filter(|(_, c)| c.is_change())
            .map(|(i, _)| i)
    }

    /// The decision for chunk `i`, if any.
    fn choice(&self, i: usize) -> Option<Choice> {
        self.choices.get(i).copied().flatten()
    }

    /// How chunk `i` stands.
    #[must_use]
    pub fn state(&self, i: usize) -> State {
        match (self.chunks.get(i).map(|c| c.kind), self.choice(i)) {
            (None | Some(Kind::Stable), _) => State::Stable,
            (_, Some(_)) => State::Resolved,
            (Some(Kind::Conflict), None) => State::Conflict,
            (Some(_), None) => State::Pending,
        }
    }

    /// The number of changed chunks.
    #[must_use]
    pub fn change_count(&self) -> usize {
        self.changes().count()
    }

    /// The number of conflicts with no decision.
    #[must_use]
    pub fn conflicts_left(&self) -> usize {
        self.changes()
            .filter(|&i| self.state(i) == State::Conflict)
            .count()
    }

    /// The number of non-conflicting changes not applied yet.
    #[must_use]
    pub fn pending(&self) -> usize {
        self.changes()
            .filter(|&i| self.state(i) == State::Pending)
            .count()
    }

    /// The number of changes (conflicting or not) with no decision.
    #[must_use]
    pub fn undecided(&self) -> usize {
        self.changes().filter(|&i| self.choice(i).is_none()).count()
    }

    /// Whether every change has a decision.
    #[must_use]
    pub fn is_resolved(&self) -> bool {
        self.changes().all(|i| self.choice(i).is_some())
    }

    /// Highlight the next change after the highlighted one; `false` at the
    /// last.
    pub fn next_change(&mut self) -> bool {
        let next = match self.selected {
            Some(s) => self.changes().find(|&i| i > s),
            None => self.changes().next(),
        };
        self.select(next)
    }

    /// Highlight the change before the highlighted one; `false` at the
    /// first.
    pub fn prev_change(&mut self) -> bool {
        let prev = match self.selected {
            Some(s) => self.changes().rev().find(|&i| i < s),
            None => self.changes().next_back(),
        };
        self.select(prev)
    }

    /// Highlight `to` when it is a change.
    fn select(&mut self, to: Option<usize>) -> bool {
        match to {
            Some(i) => {
                self.selected = Some(i);
                true
            }
            None => false,
        }
    }

    /// Take `choice` for the highlighted change; `false` with none.
    pub fn accept(&mut self, choice: Choice) -> bool {
        self.set(Some(choice))
    }

    /// Drop the highlighted change's decision; `false` with none.
    pub fn undo(&mut self) -> bool {
        self.set(None)
    }

    /// Set the highlighted change's decision.
    fn set(&mut self, choice: Option<Choice>) -> bool {
        match self.selected.and_then(|i| self.choices.get_mut(i)) {
            Some(slot) => {
                *slot = choice;
                true
            }
            None => false,
        }
    }

    /// Apply every non-conflicting change that has no decision yet: the
    /// changed side's text (yours for a change both made the same way).
    /// Returns how many were applied.
    pub fn apply_non_conflicting(&mut self) -> usize {
        let mut applied = 0usize;
        for (chunk, slot) in self.chunks.iter().zip(self.choices.iter_mut()) {
            let choice = match chunk.kind {
                Kind::Yours | Kind::Same => Choice::Yours,
                Kind::Theirs => Choice::Theirs,
                _ => continue,
            };
            if slot.is_none() {
                *slot = Some(choice);
                // MERGE-F2: a count past `usize::MAX` stays at the maximum.
                applied = applied.checked_add(1).unwrap_or(applied);
            }
        }
        applied
    }

    /// The result text of chunk `i`: a stable chunk's text, a decided
    /// change's chosen text, a pending change's base, and an undecided
    /// conflict written back with conflict markers.
    #[must_use]
    pub fn result_of(&self, i: usize) -> String {
        let Some(c) = self.chunks.get(i) else {
            return String::new();
        };
        match (c.kind, self.choice(i)) {
            (_, Some(Choice::Theirs)) => c.theirs.clone(),
            (_, Some(Choice::Yours)) => c.ours.clone(),
            (_, Some(Choice::Both)) if c.theirs.is_empty() => c.ours.clone(),
            (_, Some(Choice::Both)) => format!("{}{}", ended(&c.ours), c.theirs),
            (Kind::Conflict, None) => format!(
                "{OURS_MARKER}{}{SEP_MARKER}{}{THEIRS_MARKER}",
                ended(&c.ours),
                ended(&c.theirs)
            ),
            (_, Some(Choice::Base) | None) => c.base.clone(),
        }
    }

    /// The whole result: what saving writes.
    #[must_use]
    pub fn result(&self) -> String {
        (0..self.chunks.len()).map(|i| self.result_of(i)).collect()
    }

    /// The text chunk `i` has in `pane`.
    #[must_use]
    pub fn text(&self, i: usize, pane: Pane) -> String {
        match (pane, self.chunks.get(i)) {
            (_, None) => String::new(),
            (Pane::Theirs, Some(c)) => c.theirs.clone(),
            (Pane::Yours, Some(c)) => c.ours.clone(),
            (Pane::Base, Some(c)) => c.base.clone(),
            (Pane::Result, Some(_)) => self.result_of(i),
        }
    }

    /// The lines `pane` draws, each tagged with its changed chunk. A change
    /// with no lines in this pane draws one placeholder line.
    #[must_use]
    pub fn pane_lines(&self, pane: Pane) -> Vec<PaneLine> {
        let mut out = Vec::new();
        for (i, c) in self.chunks.iter().enumerate() {
            let chunk = c.is_change().then_some(i);
            let text = self.text(i, pane);
            if text.is_empty() && chunk.is_some() {
                out.push(PaneLine {
                    text: String::new(),
                    chunk,
                    placeholder: true,
                });
            }
            out.extend(text.lines().map(|l| PaneLine {
                text: l.to_string(),
                chunk,
                placeholder: false,
            }));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "one\ntwo\nthree\nfour\nfive\nsix\nseven\n";

    fn kinds(chunks: &[Chunk]) -> Vec<Kind> {
        chunks.iter().map(|c| c.kind).collect()
    }

    #[test]
    fn identical_sides_are_one_stable_chunk() {
        let chunks = merge3(BASE, BASE, BASE);
        assert_eq!(kinds(&chunks), [Kind::Stable]);
        assert_eq!(chunks[0].base, BASE);
    }

    #[test]
    fn one_sided_and_conflicting_changes_are_told_apart() {
        let ours = "ONE\ntwo\nthree\nFOUR\nfive\nsix\nseven\n";
        let theirs = "one\ntwo\nthree\nfour!\nfive\nsix\nSEVEN\n";
        let chunks = merge3(BASE, ours, theirs);
        assert_eq!(
            kinds(&chunks),
            [
                Kind::Yours,
                Kind::Stable,
                Kind::Conflict,
                Kind::Stable,
                Kind::Theirs
            ]
        );
        assert_eq!(chunks[2].base, "four\n");
        assert_eq!(chunks[2].ours, "FOUR\n");
        assert_eq!(chunks[2].theirs, "four!\n");
        assert_eq!(chunks[4].theirs, "SEVEN\n");
    }

    #[test]
    fn the_same_change_on_both_sides_does_not_conflict() {
        let both = "one\ntwo\nTHREE\nfour\nfive\nsix\nseven\n";
        assert_eq!(
            kinds(&merge3(BASE, both, both)),
            [Kind::Stable, Kind::Same, Kind::Stable]
        );
    }

    #[test]
    fn touching_changes_and_insertions_at_one_place_conflict() {
        let ours = "one\nTWO\nthree\nfour\nfive\nsix\nseven\n";
        let theirs = "one\ntwo\nTHREE\nfour\nfive\nsix\nseven\n";
        let chunks = merge3(BASE, ours, theirs);
        assert_eq!(kinds(&chunks), [Kind::Stable, Kind::Conflict, Kind::Stable]);
        assert_eq!(chunks[1].ours, "TWO\nthree\n");
        assert_eq!(chunks[1].theirs, "two\nTHREE\n");
        let ours = "one\nmine\ntwo\nthree\nfour\nfive\nsix\nseven\n";
        let theirs = "one\nyours\ntwo\nthree\nfour\nfive\nsix\nseven\n";
        let chunks = merge3(BASE, ours, theirs);
        assert_eq!(kinds(&chunks), [Kind::Stable, Kind::Conflict, Kind::Stable]);
        assert_eq!(chunks[1].base, "");
    }

    #[test]
    fn deletions_and_an_empty_base_merge() {
        let ours = "one\ntwo\nfour\nfive\nsix\nseven\n";
        let chunks = merge3(BASE, ours, BASE);
        assert_eq!(kinds(&chunks), [Kind::Stable, Kind::Yours, Kind::Stable]);
        assert_eq!(chunks[1].ours, "");
        let chunks = merge3("", "a\n", "b\n");
        assert_eq!(kinds(&chunks), [Kind::Conflict]);
    }

    #[test]
    fn every_chunk_concatenates_back_to_each_version() {
        let ours = "ONE\ntwo\nthree\nFOUR\nfive\nsix\n";
        let theirs = "zero\none\ntwo\nthree\nfour!\nfive\nsix\nseven\neight\n";
        let chunks = merge3(BASE, ours, theirs);
        let join = |f: fn(&Chunk) -> &str| chunks.iter().map(f).collect::<String>();
        assert_eq!(join(|c| &c.base), BASE);
        assert_eq!(join(|c| &c.ours), ours);
        assert_eq!(join(|c| &c.theirs), theirs);
    }

    fn editor() -> MergeEditor {
        let ours = "ONE\ntwo\nthree\nFOUR\nfive\nsix\nseven\n";
        let theirs = "one\ntwo\nthree\nfour!\nfive\nsix\nSEVEN\n";
        MergeEditor::new("f.txt".into(), merge3(BASE, ours, theirs), true)
    }

    #[test]
    fn an_undecided_editor_writes_markers_and_the_base_for_pending_changes() {
        let m = editor();
        assert_eq!(m.selected, Some(2), "the first conflict is highlighted");
        assert_eq!(
            (m.change_count(), m.conflicts_left(), m.pending()),
            (3, 1, 2)
        );
        assert_eq!(
            m.result(),
            "one\ntwo\nthree\n<<<<<<< yours\nFOUR\n=======\nfour!\n>>>>>>> theirs\nfive\nsix\nseven\n"
        );
        assert!(!m.is_resolved());
        assert_eq!(m.undecided(), 3);
        assert_eq!(m.state(0), State::Pending);
        assert_eq!(m.state(1), State::Stable);
        assert_eq!(m.state(2), State::Conflict);
    }

    #[test]
    fn accepting_each_side_both_and_base_builds_the_result() {
        for (choice, middle) in [
            (Choice::Theirs, "four!\n"),
            (Choice::Yours, "FOUR\n"),
            (Choice::Both, "FOUR\nfour!\n"),
            (Choice::Base, "four\n"),
        ] {
            let mut m = editor();
            assert!(m.accept(choice));
            assert_eq!(m.apply_non_conflicting(), 2);
            assert!(m.is_resolved());
            assert_eq!(
                m.result(),
                format!("ONE\ntwo\nthree\n{middle}five\nsix\nSEVEN\n"),
                "{choice:?}"
            );
            assert_eq!(m.state(2), State::Resolved);
        }
    }

    #[test]
    fn apply_non_conflicting_keeps_decisions_already_taken() {
        let mut m = editor();
        m.selected = Some(0);
        assert!(m.accept(Choice::Base));
        assert_eq!(m.apply_non_conflicting(), 1);
        assert!(
            m.result().starts_with("one\n"),
            "the ignored change stays ignored"
        );
        assert_eq!(m.apply_non_conflicting(), 0);
        assert!(m.undo());
        assert_eq!(m.state(0), State::Pending);
    }

    #[test]
    fn next_and_prev_walk_the_changes_and_stop_at_the_ends() {
        let mut m = editor();
        assert!(m.next_change());
        assert_eq!(m.selected, Some(4));
        assert!(!m.next_change());
        assert_eq!(m.selected, Some(4));
        assert!(m.prev_change());
        assert!(m.prev_change());
        assert_eq!(m.selected, Some(0));
        assert!(!m.prev_change());
        let mut none = MergeEditor::new("f".into(), merge3("a\n", "a\n", "a\n"), true);
        assert_eq!(none.selected, None);
        assert!(
            !none.next_change()
                && !none.prev_change()
                && !none.accept(Choice::Yours)
                && !none.undo()
        );
        assert!(none.is_resolved());
        none.selected = None;
        assert_eq!(none.result(), "a\n");
    }

    #[test]
    fn panes_tag_change_lines_and_show_a_deletion_as_a_placeholder() {
        let ours = "one\ntwo\nfour\nfive\nsix\nseven\n";
        let m = MergeEditor::new("f".into(), merge3(BASE, ours, BASE), true);
        let yours = m.pane_lines(Pane::Yours);
        let gap = yours.iter().find(|l| l.chunk == Some(1)).unwrap();
        assert!(gap.placeholder && gap.text.is_empty());
        let theirs = m.pane_lines(Pane::Theirs);
        assert_eq!(theirs.len(), 7);
        assert_eq!(theirs[2].text, "three");
        assert_eq!(theirs[2].chunk, Some(1));
        assert_eq!(m.pane_lines(Pane::Base).len(), 7);
        assert_eq!(
            m.pane_lines(Pane::Result).len(),
            7,
            "pending shows the base"
        );
        assert_eq!(m.text(99, Pane::Result), "");
        assert_eq!(m.state(99), State::Stable);
    }

    #[test]
    fn a_marker_file_becomes_conflicts_with_no_base() {
        let text = "a\n<<<<<<< HEAD\nmine\n=======\nyours\n>>>>>>> b\nz\n";
        let chunks = from_markers(text);
        assert_eq!(kinds(&chunks), [Kind::Stable, Kind::Conflict, Kind::Stable]);
        assert_eq!(chunks[1].ours, "mine\n");
        assert_eq!(chunks[1].base, "");
        assert_eq!(from_markers("plain\n"), [] as [Chunk; 0]);
        let mut m = MergeEditor::new("f".into(), chunks, false);
        assert!(m.accept(Choice::Theirs));
        assert_eq!(m.result(), "a\nyours\nz\n");
    }

    #[test]
    fn a_side_without_a_final_newline_still_gets_its_own_marker_line() {
        let mut m = MergeEditor::new("f".into(), merge3("a\n", "b", "c"), true);
        assert_eq!(m.result(), "<<<<<<< yours\nb\n=======\nc\n>>>>>>> theirs\n");
        assert!(m.accept(Choice::Both));
        assert_eq!(m.result(), "b\nc");
    }
}

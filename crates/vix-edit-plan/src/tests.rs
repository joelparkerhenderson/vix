use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use proptest::prelude::*;

use super::*;

/// An in-memory host: files, read-only paths, unreadable paths, and paths
/// whose write fails.
#[derive(Default)]
struct Mem {
    files: HashMap<PathBuf, String>,
    read_only: HashSet<PathBuf>,
    unreadable: HashSet<PathBuf>,
    failing: HashSet<PathBuf>,
}

impl Mem {
    fn with(files: &[(&str, &str)]) -> Self {
        Self {
            files: files
                .iter()
                .map(|(p, t)| (PathBuf::from(p), (*t).to_string()))
                .collect(),
            ..Self::default()
        }
    }

    fn text(&self, p: &str) -> Option<&str> {
        self.files.get(Path::new(p)).map(String::as_str)
    }
}

impl Target for Mem {
    fn current(&mut self, path: &Path) -> Current {
        if self.read_only.contains(path) {
            return Current::ReadOnly;
        }
        if self.unreadable.contains(path) {
            return Current::Unreadable("denied".into());
        }
        self.files
            .get(path)
            .map_or(Current::Missing, |t| Current::Text(t.clone()))
    }
    fn write(&mut self, path: &Path, _before: &str, after: &str) -> Result<Wrote, String> {
        if self.failing.contains(path) {
            return Err("disk full".into());
        }
        self.files.insert(path.to_path_buf(), after.to_string());
        Ok(Wrote::Disk)
    }
    fn exists(&mut self, path: &Path) -> bool {
        self.files.contains_key(path)
    }
    fn create(&mut self, path: &Path, text: &str) -> Result<(), String> {
        self.files.insert(path.to_path_buf(), text.to_string());
        Ok(())
    }
    fn rename(&mut self, from: &Path, to: &Path) -> Result<(), String> {
        let text = self.files.remove(from).ok_or("gone")?;
        self.files.insert(to.to_path_buf(), text);
        Ok(())
    }
    fn remove(&mut self, path: &Path) -> Result<(), String> {
        self.files
            .remove(path)
            .map(|_| ())
            .ok_or_else(|| "gone".into())
    }
}

fn whole(path: &str, from: &str, to: &str) -> FileOp {
    FileOp::edit(path, Some(Fingerprint::of(from)), Change::Whole(to.into()))
}

#[test]
fn fingerprints_are_stable_fnv1a() {
    assert_eq!(Fingerprint::of("").value(), 0xcbf2_9ce4_8422_2325);
    assert_eq!(Fingerprint::of("a").value(), 0xaf63_dc4c_8601_ec8c);
    let f = Fingerprint::of("hello\n");
    assert_eq!(Fingerprint::from_value(f.value()), f);
    assert!(f.matches("hello\n"));
    assert!(!f.matches("hello"));
}

#[test]
fn an_edit_planned_from_older_text_is_skipped_and_the_rest_apply() {
    let mut mem = Mem::with(&[("a", "one\n"), ("b", "two\n")]);
    let plan: EditPlan = [whole("a", "one\n", "ONE\n"), whole("b", "old\n", "TWO\n")]
        .into_iter()
        .collect();
    let out = apply(&plan, &mut mem);
    assert_eq!(
        out.files,
        vec![
            (PathBuf::from("a"), FileOutcome::Written),
            (PathBuf::from("b"), FileOutcome::Skipped(Skip::Changed)),
        ]
    );
    assert_eq!(mem.text("a"), Some("ONE\n"));
    assert_eq!(mem.text("b"), Some("two\n"), "the newer text survives");
    assert_eq!(out.changed().collect::<Vec<_>>(), vec![Path::new("a")]);
    assert_eq!(
        out.skipped().collect::<Vec<_>>(),
        vec![(Path::new("b"), &Skip::Changed)]
    );
}

#[test]
fn missing_read_only_unreadable_unchanged_and_failed_edits_are_reported() {
    let mut mem = Mem::with(&[("ro", "x"), ("nr", "x"), ("same", "x"), ("fail", "x")]);
    mem.read_only.insert("ro".into());
    mem.unreadable.insert("nr".into());
    mem.failing.insert("fail".into());
    let plan: EditPlan = [
        whole("gone", "x", "y"),
        whole("ro", "x", "y"),
        whole("nr", "x", "y"),
        whole("same", "x", "x"),
        whole("fail", "x", "y"),
        FileOp::edit("same", None, Change::Whole("z".into())),
    ]
    .into_iter()
    .collect();
    let out = apply(&plan, &mut mem);
    let kinds: Vec<FileOutcome> = out.files.into_iter().map(|(_, o)| o).collect();
    assert_eq!(
        kinds,
        vec![
            FileOutcome::Skipped(Skip::Missing),
            FileOutcome::Skipped(Skip::ReadOnly),
            FileOutcome::Skipped(Skip::Unreadable("denied".into())),
            FileOutcome::Unchanged,
            FileOutcome::Skipped(Skip::Failed("disk full".into())),
            FileOutcome::Written,
        ]
    );
    assert_eq!(mem.text("same"), Some("z"), "no fingerprint: applies as is");
}

#[test]
fn creates_renames_and_deletes_keep_existing_files_unless_told() {
    let mut mem = Mem::with(&[("a", "A"), ("b", "B"), ("c", "C")]);
    let plan: EditPlan = [
        FileOp::create("a", "new", false),
        FileOp::create("n", "new", false),
        FileOp::rename("b", "c", false),
        FileOp::rename("b", "d", false),
        FileOp::rename("zz", "e", true),
        FileOp::delete("c", Some(Fingerprint::of("other"))),
        FileOp::delete("c", Some(Fingerprint::of("C"))),
        FileOp::delete("c", None),
        FileOp::create("a", "over", true),
    ]
    .into_iter()
    .collect();
    let out = apply(&plan, &mut mem);
    let kinds: Vec<FileOutcome> = out.files.into_iter().map(|(_, o)| o).collect();
    assert_eq!(
        kinds,
        vec![
            FileOutcome::Skipped(Skip::Exists),
            FileOutcome::Created,
            FileOutcome::Skipped(Skip::Exists),
            FileOutcome::Renamed,
            FileOutcome::Skipped(Skip::Missing),
            FileOutcome::Skipped(Skip::Changed),
            FileOutcome::Deleted,
            FileOutcome::Skipped(Skip::Missing),
            FileOutcome::Created,
        ]
    );
    assert_eq!(mem.text("a"), Some("over"));
    assert_eq!(mem.text("d"), Some("B"));
    assert_eq!(mem.text("c"), None);
    assert_eq!(mem.text("n"), Some("new"));
}

#[test]
fn ranges_resolve_in_the_negotiated_encoding() {
    let text = "let foo = 1;\nbar(foo);\n";
    let edit = |line, s, e| RangeEdit::new(Position::new(line, s), Position::new(line, e), "baz");
    let change = Change::Ranges {
        encoding: Encoding::Utf16,
        edits: vec![edit(0, 4, 7), edit(1, 4, 7)],
    };
    assert_eq!(change.apply(text), "let baz = 1;\nbar(baz);\n");
    // The x after a wide character: column 9 in UTF-16, 11 in UTF-8.
    let wide = "fn main() {\n    let \u{754c}x = 1;\n}\n";
    for (encoding, col) in [
        (Encoding::Utf16, 9),
        (Encoding::Utf8, 11),
        (Encoding::Utf32, 9),
    ] {
        let change = Change::Ranges {
            encoding,
            edits: vec![RangeEdit::new(
                Position::new(1, col),
                Position::new(1, col + 1),
                "y",
            )],
        };
        assert_eq!(
            change.apply(wide),
            "fn main() {\n    let \u{754c}y = 1;\n}\n"
        );
    }
    // Past the last line: the end; reversed ends are put in order.
    let change = Change::Ranges {
        encoding: Encoding::default(),
        edits: vec![RangeEdit::new(
            Position::new(9, 0),
            Position::new(9, 0),
            "!",
        )],
    };
    assert_eq!(change.apply("a\n"), "a\n!");
    let change = Change::Ranges {
        encoding: Encoding::Utf32,
        edits: vec![RangeEdit::new(Position::new(0, 2), Position::new(0, 0), "")],
    };
    assert_eq!(change.apply("abc"), "c");
}

#[test]
fn a_plan_lists_its_paths_and_sources() {
    let mut plan = EditPlan::new();
    assert!(plan.is_empty());
    plan.push(whole("a", "x", "y"));
    plan.push(FileOp::rename("b", "c", false));
    assert_eq!(plan.len(), 2);
    assert_eq!(
        plan.paths().collect::<Vec<_>>(),
        vec![Path::new("a"), Path::new("b")]
    );
    assert_eq!(plan.ops()[0].source(), Some(Fingerprint::of("x")));
    assert_eq!(plan.ops()[1].source(), None);
}

/// `text` with the ranges `(line, from, to_line, to, new)` applied.
fn ranged(text: &str, edits: &[(u32, u32, u32, u32, &str)]) -> String {
    let edits = edits
        .iter()
        .map(|&(l0, c0, l1, c1, new)| {
            RangeEdit::new(Position::new(l0, c0), Position::new(l1, c1), new)
        })
        .collect();
    Change::Ranges {
        encoding: Encoding::Utf16,
        edits,
    }
    .apply(text)
}

/// T960: edits sharing a start keep their order in the array, as the
/// protocol says, and a replacement never consumes an insertion.
#[test]
fn edits_at_one_position_apply_in_array_order() {
    let insert = |new| (0, 1, 0, 1, new);
    let replace = (0, 1, 0, 2, "B");
    assert_eq!(ranged("xy", &[insert("A"), insert("B")]), "xABy");
    assert_eq!(ranged("xy", &[insert("A"), replace]), "xAB");
    assert_eq!(ranged("xy", &[replace, insert("A")]), "xAB");
}

/// T960: a column past a line's end is that line's end, before its
/// terminator; only a range ending on the next line removes the break.
#[test]
fn an_overlong_column_keeps_the_line_break() {
    assert_eq!(ranged("one\ntwo", &[(0, 0, 0, 999, "A")]), "A\ntwo");
    assert_eq!(ranged("one\r\ntwo", &[(0, 0, 0, 999, "A")]), "A\r\ntwo");
    assert_eq!(
        ranged("one\r\ntwo", &[(0, 999, 0, 999, "!")]),
        "one!\r\ntwo"
    );
    assert_eq!(ranged("one\r\ntwo", &[(0, 0, 1, 0, "A")]), "Atwo");
}

proptest! {
    #[test]
    fn no_ranges_leave_the_text_alone(text in ".{0,64}") {
        let change = Change::Ranges { encoding: Encoding::Utf16, edits: Vec::new() };
        prop_assert_eq!(change.apply(&text), text);
    }

    #[test]
    fn a_fingerprint_matches_only_its_own_text(a in ".{0,32}", b in ".{0,32}") {
        prop_assert!(Fingerprint::of(&a).matches(&a));
        if a != b {
            // FNV-1a can collide, but not on inputs this small in practice.
            prop_assert_ne!(Fingerprint::of(&a), Fingerprint::of(&b));
        }
    }
}

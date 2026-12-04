//! A multi-file edit as data (T828): build a `vix_edit_plan::EditPlan` (edit,
//! create, rename, delete) and `apply` it to a `Target` of your own, here
//! an in-memory file set. Replace in Files, Structural Replace, language-
//! server workspace edits and coding-agent writes all build this one type.
//!
//! Self-checking: it panics unless each operation has the outcome the plan
//! promises, including the edit whose file changed after the plan was made,
//! which is skipped rather than written over.
//!
//! Run with: `cargo run --example edit_plan_apply`
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]
#![warn(clippy::pedantic)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use vix::edit_plan::{
    Change, Current, EditPlan, Encoding, FileOp, FileOutcome, Fingerprint, Position, RangeEdit,
    Skip, Target, Wrote, apply,
};

/// A `Target` that keeps files in a map. The App shell's own target writes
/// open buffers and saves the rest through its file authority.
#[derive(Default)]
struct Memory {
    files: BTreeMap<PathBuf, String>,
}

impl Target for Memory {
    fn current(&mut self, path: &Path) -> Current {
        self.files
            .get(path)
            .map_or(Current::Missing, |t| Current::Text(t.clone()))
    }
    fn write(&mut self, path: &Path, _before: &str, after: &str) -> Result<Wrote, String> {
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
        let text = self.files.remove(from).ok_or("no such file")?;
        self.files.insert(to.to_path_buf(), text);
        Ok(())
    }
    fn remove(&mut self, path: &Path) -> Result<(), String> {
        self.files
            .remove(path)
            .map(drop)
            .ok_or_else(|| "no such file".to_string())
    }
}

fn main() {
    let mut disk = Memory::default();
    for (path, text) in [
        ("notes.txt", "colour\n"),
        ("lib.rs", "fn old_name() {}\nfn main() { old_name(); }\n"),
        ("stale.txt", "planned from this\n"),
        ("draft.md", "# Draft\n"),
        ("junk.tmp", "x"),
    ] {
        disk.files.insert(PathBuf::from(path), text.to_string());
    }

    // Each edit records the fingerprint of the text it was planned from.
    let print = |p: &str| Fingerprint::of(&disk.files[Path::new(p)]);
    let mut plan = EditPlan::new();
    plan.push(FileOp::edit(
        "notes.txt",
        Some(print("notes.txt")),
        Change::Whole("color\n".into()),
    ));
    plan.push(FileOp::edit(
        "lib.rs",
        Some(print("lib.rs")),
        Change::Ranges {
            encoding: Encoding::Utf16,
            edits: vec![
                RangeEdit::new(Position::new(0, 3), Position::new(0, 11), "new_name"),
                RangeEdit::new(Position::new(1, 12), Position::new(1, 20), "new_name"),
            ],
        },
    ));
    plan.push(FileOp::edit(
        "stale.txt",
        Some(print("stale.txt")),
        Change::Whole("plan\n".into()),
    ));
    plan.push(FileOp::create("CHANGES.md", "- renamed old_name\n", false));
    plan.push(FileOp::rename("draft.md", "final.md", false));
    plan.push(FileOp::delete("junk.tmp", None));
    println!(
        "plan: {} operations on {:?}",
        plan.len(),
        plan.paths().collect::<Vec<_>>()
    );

    // Someone edits stale.txt after the plan was made.
    disk.files
        .insert(PathBuf::from("stale.txt"), "edited since\n".into());

    let outcome = apply(&plan, &mut disk);
    for (path, result) in &outcome.files {
        println!("{:<10} {result:?}", path.display());
    }
    let results: Vec<&FileOutcome> = outcome.files.iter().map(|(_, o)| o).collect();
    assert_eq!(
        results,
        [
            &FileOutcome::Written,
            &FileOutcome::Written,
            &FileOutcome::Skipped(Skip::Changed),
            &FileOutcome::Created,
            &FileOutcome::Renamed,
            &FileOutcome::Deleted,
        ]
    );
    assert_eq!(disk.files[Path::new("notes.txt")], "color\n");
    assert_eq!(
        disk.files[Path::new("lib.rs")],
        "fn new_name() {}\nfn main() { new_name(); }\n"
    );
    assert_eq!(
        disk.files[Path::new("stale.txt")],
        "edited since\n",
        "a stale edit is skipped"
    );
    assert!(
        disk.files.contains_key(Path::new("final.md"))
            && !disk.files.contains_key(Path::new("draft.md"))
    );
    assert!(!disk.files.contains_key(Path::new("junk.tmp")));
    assert_eq!(outcome.changed().count(), 5);
    println!("ok: edit_plan_apply");
}

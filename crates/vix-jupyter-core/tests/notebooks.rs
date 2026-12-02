//! The notebook corpus (T804): notebooks written by Jupyter's own
//! `nbformat` (see `tests/notebooks/`) must come back byte for byte when
//! nothing is edited, every cell Vix rewrites must come out as Jupyter
//! writes it, and an edit must change only what Jupyter's would.

use std::path::{Path, PathBuf};

use vix_jupyter_core::notebook::{self, CellKind, Notebook};

fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/notebooks")
}

fn read(name: &str) -> String {
    std::fs::read_to_string(dir().join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn corpus() -> Vec<(String, String)> {
    let mut names: Vec<String> = std::fs::read_dir(dir())
        .unwrap_or_else(|e| panic!("tests/notebooks: {e}"))
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| {
            Path::new(n)
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("ipynb"))
        })
        .collect();
    names.sort();
    assert!(names.len() >= 6, "{names:?}");
    names.into_iter().map(|n| (read(&n), n)).collect()
}

#[test]
fn an_unedited_notebook_saves_byte_for_byte() {
    for (text, name) in corpus() {
        let nb = Notebook::parse(&text).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(nb.is_unchanged(), "{name}");
        assert_eq!(nb.to_text(), text, "{name}");
    }
}

#[test]
fn every_rewritten_cell_matches_jupyters_writer() {
    for (text, name) in corpus() {
        let mut nb = Notebook::parse(&text).unwrap();
        for i in 0..nb.len() {
            let source = nb.cell(i).unwrap().source();
            nb.set_source(i, &format!("{source} changed"));
            nb.set_source(i, &source);
        }
        assert!(nb.is_empty() || !nb.is_unchanged(), "{name}");
        assert_eq!(nb.to_text(), text, "{name}");
    }
}

#[test]
fn edits_match_what_jupyter_saves() {
    // basic-4.5.edited.ipynb was written by nbformat after the same edits.
    let mut nb = Notebook::parse(&read("basic-4.5.ipynb")).unwrap();
    assert!(nb.set_source(1, "x = 2\nx * 3"));
    let i = nb.insert(1, &CellKind::Markdown);
    nb.set_id(i, "new-md");
    nb.set_source(i, "Added");
    assert!(nb.clear_outputs(3));
    assert_eq!(nb.to_text(), read("basic-4.5.edited.ipynb"));
}

#[test]
fn widgets_metadata_and_unknown_fields_survive_an_edit() {
    for name in ["widgets-4.5.ipynb", "unknown-fields-4.5.ipynb"] {
        let original = read(name);
        let mut nb = Notebook::parse(&original).unwrap();
        let i = nb.insert(nb.len(), &CellKind::Code);
        nb.set_source(i, "print(2)");
        let saved = nb.to_text();
        assert!(saved.len() > original.len());
        // Everything before the new cell is the original, byte for byte.
        let cut = original.find("\n ],\n").unwrap();
        assert_eq!(&saved[..cut], &original[..cut], "{name}");
        let again = Notebook::parse(&saved).unwrap();
        assert_eq!(again.metadata(), nb.metadata());
        for marker in [
            "x_top_level",
            "x_output_field",
            "application/vnd.jupyter.widget-state+json",
        ] {
            assert_eq!(saved.contains(marker), original.contains(marker), "{name}");
        }
        // Removing it gives back the original exactly.
        nb.remove(i);
        assert_eq!(nb.to_text(), original);
    }
}

#[test]
fn old_minor_versions_get_no_cell_ids() {
    for name in ["old-4.0.ipynb", "old-4.4.ipynb"] {
        let mut nb = Notebook::parse(&read(name)).unwrap();
        assert_eq!(nb.version().0, 4);
        assert_eq!(nb.language().as_deref(), Some("R"));
        let i = nb.insert(0, &CellKind::Code);
        assert!(nb.cell(i).unwrap().id().is_none(), "{name}");
        let saved = nb.to_text();
        assert!(!saved.contains("\"id\""), "{name}");
        // These two were written without a final newline; a save keeps that.
        assert!(saved.ends_with('}'), "{name}");
    }
}

#[test]
fn large_outputs_round_trip_and_clear() {
    let original = read("large-outputs-4.5.ipynb");
    let mut nb = Notebook::parse(&original).unwrap();
    assert_eq!(nb.cell(0).unwrap().outputs().len(), 1);
    assert!(nb.clear_all_outputs());
    let cleared = nb.to_text();
    assert!(cleared.len() < original.len() / 10, "{}", cleared.len());
    let again = Notebook::parse(&cleared).unwrap();
    assert!(again.cells().iter().all(|c| c.outputs().is_empty()));
}

#[test]
fn the_plain_text_view() {
    let nb = Notebook::parse(&read("basic-4.5.ipynb")).unwrap();
    let text = notebook::plain_text(&nb);
    assert!(
        text.starts_with("# %% [markdown] id=md-intro\n# Caf"),
        "{text}"
    );
    assert!(
        text.contains("# %% [code] In[1] id=code-1\nimport math\n"),
        "{text}"
    );
    assert!(text.contains("# > hello 21\n# > 42\n"), "{text}");
    assert!(
        text.contains("# > ZeroDivisionError: division by zero\n"),
        "{text}"
    );
    assert!(text.contains("# > <image/png, ~"), "{text}");
    assert!(text.contains("# %% [raw] id=raw-1\n"), "{text}");
    assert!(!text.contains('\u{1b}'));
}

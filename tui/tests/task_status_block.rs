//! The run status block of `tasks.md` (T888, `spec/test` "Generated run
//! status") is what `list_commands --write` would write, and the counter
//! reads checkboxes, subtasks and headings as the spec says.

use std::fs;

use crate::spec_refs::repo;
use crate::task_status::{COMMAND, END, START, State, render, tasks, with_status};

#[test]
fn the_tasks_md_status_block_is_current() {
    let path = repo().join("tasks.md");
    let text = fs::read_to_string(&path).expect("tasks.md");
    let (found, problems) = tasks(&text);
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    assert!(found.len() > 400, "tasks.md is read: {} tasks", found.len());
    let expected =
        with_status(&text).unwrap_or_else(|| panic!("tasks.md has no {START} … {END} block"));
    assert!(
        text == expected,
        "the run status in tasks.md is stale: run {COMMAND} and commit tasks.md"
    );
}

const PLANTED: &str = "# Tasks\n\n\
    Quoted, not a marker: `<!-- status:start -->`.\n\n\
    <!-- status:start -->\n<!-- status:end -->\n\n\
    ## Run A\n\n\
    - [x] **T1 — one.**\n\
    - [ ] **T2 — two.**\n\
    \x20 - [x] **T2a — a subtask.**\n\
    \x20 - [x] **(b) not a task id.**\n\
    ## Run B | pipes\n\n\
    - [~] **T3 — started.**\n\
    - [x] **T4 — done.**\n\
    ```text\n- [ ] **T5 — in a fence, not a task.**\n```\n";

#[test]
fn the_counter_reads_states_subtasks_and_headings() {
    let (found, problems) = tasks(PLANTED);
    assert!(problems.is_empty(), "{problems:?}");
    let ids: Vec<(&str, State, &str)> = found
        .iter()
        .map(|t| (t.id.as_str(), t.state, t.heading.as_str()))
        .collect();
    assert_eq!(
        ids,
        [
            ("T1", State::Ticked, "Run A"),
            ("T2", State::Open, "Run A"),
            ("T2a", State::Ticked, "Run A"),
            ("T3", State::Partial, "Run B | pipes"),
            ("T4", State::Ticked, "Run B | pipes"),
        ]
    );
    let block = render(&found);
    assert!(
        block.contains("**5 tasks: 3 ticked, 1 partial, 1 open.**"),
        "{block}"
    );
    assert!(block.contains("| Run A | 2 | 0 | 1 | T2 |"), "{block}");
    assert!(
        block.contains("| Run B \\| pipes | 1 | 1 | 0 | T3 (partial) |"),
        "{block}"
    );
    assert!(block.contains("| **All** | 3 | 1 | 1 | |"), "{block}");
}

#[test]
fn ticking_a_box_without_regenerating_is_stale() {
    let current = with_status(PLANTED).expect("markers");
    assert_eq!(with_status(&current).as_deref(), Some(current.as_str()));
    assert!(current.contains(
        "Quoted, not a marker: `<!-- status:start -->`.\n\n<!-- status:start -->\n\nGenerated"
    ));
    let ticked = current.replacen("- [ ] **T2", "- [x] **T2", 1);
    let regenerated = with_status(&ticked).expect("markers");
    assert_ne!(ticked, regenerated, "a tick changes the block");
    assert!(regenerated.contains("**5 tasks: 4 ticked, 1 partial, 0 open.**"));
}

#[test]
fn an_unknown_checkbox_is_a_problem_and_no_markers_is_none() {
    let (found, problems) = tasks("## Run\n- [X] **T9 — capital.**\n");
    assert_eq!(found.len(), 0, "{found:?}");
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("T9"), "{problems:?}");
    assert_eq!(with_status("- [x] **T1 — no markers.**\n"), None);
}

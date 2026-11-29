//! Inline blame off the UI thread (T800e): the rest, stale answers and the
//! cache, with a fake runner; and the real git runner end to end.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use super::{REST, fake_runner};
use crate::app::App;
use crate::app::git::tests::{app_with, goto_line, render, set_text};

/// An app on a ten-line committed file with inline blame on and a fake
/// runner that takes `delay`, plus its run counter.
fn fake_app(tag: &str, delay: Duration) -> (App, Arc<AtomicUsize>) {
    let body = "row 1\nrow 2\nrow 3\nrow 4\nrow 5\nrow 6\nrow 7\nrow 8\nrow 9\nrow 10\n";
    let (_d, mut app) = app_with(tag, &[("a.txt", body)]);
    app.settings.subsystems.inline_blame = true;
    let count = Arc::new(AtomicUsize::new(0));
    app.inline_blame
        .set_runner(fake_runner(delay, Arc::clone(&count)));
    (app, count)
}

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

#[test]
fn a_held_key_blames_nothing_until_the_cursor_rests() {
    let (mut app, count) = fake_app("ib-rest", Duration::ZERO);
    let t0 = Instant::now();
    // `j` held: a new line every 30 ms, never resting.
    for n in 0..8u32 {
        goto_line(&mut app, usize::try_from(n).unwrap());
        app.refresh_inline_blame_at(t0 + ms(30) * n);
    }
    assert_eq!(app.inline_blame.runs, 0, "no blame while moving");
    assert!(
        app.inline_blame_busy(),
        "one is owed for the line it stopped on"
    );
    // Not yet rested.
    app.refresh_inline_blame_at(t0 + ms(209) + REST);
    assert_eq!(app.inline_blame.runs, 0);
    // Rested: one blame, for the last line only.
    app.refresh_inline_blame_at(t0 + ms(210) + REST);
    assert_eq!(app.inline_blame.runs, 1);
    app.land_inline_blame(true);
    assert!(!app.inline_blame_busy());
    assert_eq!(count.load(Ordering::SeqCst), 1);
    let screen = render(&mut app);
    assert!(
        screen.contains("blamed 8"),
        "the rested line's note is drawn"
    );
    assert!(!screen.contains("blamed 7"), "no other line has one");
}

#[test]
fn an_answer_for_a_line_the_cursor_left_is_cached_not_shown() {
    let (mut app, count) = fake_app("ib-stale", ms(80));
    let t0 = Instant::now();
    goto_line(&mut app, 1);
    app.refresh_inline_blame_at(t0);
    app.refresh_inline_blame_at(t0 + REST);
    assert_eq!(app.inline_blame.runs, 1, "line 2 is being blamed");
    // The cursor leaves before the answer lands.
    goto_line(&mut app, 4);
    app.refresh_inline_blame_at(t0 + REST + ms(10));
    app.land_inline_blame(true);
    assert!(
        !render(&mut app).contains("blamed"),
        "line 2's answer is dropped"
    );
    // Line 5 is still owed and starts once the first one is done.
    app.refresh_inline_blame_at(t0 + REST + ms(10) + REST);
    assert_eq!(app.inline_blame.runs, 2);
    app.land_inline_blame(true);
    assert!(render(&mut app).contains("blamed 5"));
    // Back on line 2: shown at once from the cache, no new run.
    goto_line(&mut app, 1);
    app.refresh_inline_blame_at(t0 + ms(1000));
    assert!(render(&mut app).contains("blamed 2"));
    assert!(!app.inline_blame_busy());
    assert_eq!(count.load(Ordering::SeqCst), 2);
}

#[test]
fn an_edit_or_a_git_refresh_asks_again() {
    let (mut app, count) = fake_app("ib-cache", Duration::ZERO);
    app.wait_for_inline_blame();
    assert_eq!(count.load(Ordering::SeqCst), 1);
    // The same spot again: cached.
    goto_line(&mut app, 3);
    app.wait_for_inline_blame();
    goto_line(&mut app, 0);
    app.wait_for_inline_blame();
    assert_eq!(
        count.load(Ordering::SeqCst),
        2,
        "line 1 came from the cache"
    );
    // An edit changes the buffer revision: the line is blamed again.
    set_text(&mut app, "changed\nline 2\n");
    app.wait_for_inline_blame();
    assert_eq!(count.load(Ordering::SeqCst), 3);
    // A git refresh (a commit, a checkout) drops the cache.
    app.refresh_git();
    goto_line(&mut app, 1);
    app.wait_for_inline_blame();
    goto_line(&mut app, 0);
    app.wait_for_inline_blame();
    assert_eq!(count.load(Ordering::SeqCst), 5);
}

#[test]
fn turning_it_off_abandons_the_blame_in_flight() {
    let (mut app, _count) = fake_app("ib-off", ms(50));
    let t0 = Instant::now();
    app.refresh_inline_blame_at(t0);
    app.refresh_inline_blame_at(t0 + REST);
    assert!(app.inline_blame_busy());
    app.run_git_action("git.blame_inline");
    assert!(!app.settings.subsystems.inline_blame);
    assert!(!app.inline_blame_busy());
    assert!(app.inline_blame.spot().is_none());
    std::thread::sleep(ms(80));
    app.refresh_inline_blame();
    assert!(!render(&mut app).contains("blamed"));
}

#[test]
fn the_git_runner_blames_on_a_worker() {
    let (_d, mut app) = app_with("ib-git", &[("a.txt", "one\ntwo\n")]);
    app.settings.subsystems.inline_blame = true;
    let start = Instant::now();
    app.refresh_inline_blame();
    assert!(start.elapsed() < ms(50), "nothing waits for git");
    assert!(app.inline_blame_busy());
    assert!(app.poll_interval() <= ms(50), "the loop ticks to start it");
    app.wait_for_inline_blame();
    assert!(render(&mut app).contains("seed"), "committed note drawn");
}

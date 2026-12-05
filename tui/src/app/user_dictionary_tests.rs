//! T973: words added to the personal dictionary at the same time each keep
//! their own line.

use crate::app::App;

#[test]
fn words_added_at_the_same_time_each_keep_their_own_line() {
    let words = |w: usize| (0..100).map(move |i| format!("t973w{w}n{i}"));
    std::thread::scope(|scope| {
        for w in 0..8 {
            scope.spawn(move || words(w).for_each(|word| App::persist_user_word(&word)));
        }
    });
    let stored = App::load_user_words();
    let missing: Vec<String> = (0..8)
        .flat_map(words)
        .filter(|word| !stored.contains(word))
        .collect();
    assert_eq!(missing, [] as [String; 0]);
}

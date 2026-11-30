//! Smoke test against the repo's real `dictionaries/en` Hunspell files.
//!
//! Ignored by default because that directory is large and not always present;
//! run with `cargo test -p vix-spellcheck -- --ignored --nocapture`.

use std::path::Path;
use vix_spellcheck::SpellChecker;

#[test]
#[ignore = "needs the repo's large, sometimes-absent ./dictionaries/en set"]
fn real_en_dictionary_loads_and_suggests() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../dictionaries");
    let sc = SpellChecker::load(&dir, "en").expect("load en dictionary");
    assert!(sc.check("hello"));
    assert!(sc.check("dictionary"));
    assert!(!sc.check("teh"));
    let sugg = sc.suggest("teh");
    assert!(
        sugg.iter().any(|s| s == "the"),
        "expected 'the' among {sugg:?}"
    );
    let spans = sc.misspellings_in("This sentnce has a typoe in it.", 0);
    assert_eq!(spans.len(), 2, "two misspelled words");
}

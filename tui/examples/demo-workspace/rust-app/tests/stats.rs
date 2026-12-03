//! Tests of the word statistics. `opt_in_failure` fails only when
//! `VIX_FIXTURE_FAIL` is set, so the Test panel has a failure to show.

use demo_app::{mean_length, summarize};

#[test]
fn counts_words_and_letters() {
    let words = summarize("😀 ok").words;
    assert_eq!(words, 2);
    assert_eq!(summarize("😀 ok").letters, 3);
}

#[test]
fn mean_length_of_no_words_is_none() {
    assert_eq!(mean_length(&summarize("  ")), None);
    assert_eq!(mean_length(&summarize("ab cdef")), Some(3.0));
}

#[test]
fn opt_in_failure() {
    let fail = std::env::var_os("VIX_FIXTURE_FAIL").is_some();
    assert!(!fail, "VIX_FIXTURE_FAIL is set: this test fails on purpose");
}

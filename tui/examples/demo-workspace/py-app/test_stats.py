"""Tests of the word statistics. test_opt_in_failure fails only when
VIX_FIXTURE_FAIL is set, so the Test panel has a failure to show."""

import os

from stats import mean_length, summarize


def test_summarize_counts_words():
    words = summarize("😀 ok").words
    assert words == 2


def test_mean_length():
    assert mean_length(summarize("ab cdef")) == 3.0


def test_opt_in_failure():
    fail = os.environ.get("VIX_FIXTURE_FAIL")
    assert fail is None, "VIX_FIXTURE_FAIL is set: this test fails on purpose"

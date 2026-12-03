package main

import (
	"os"
	"testing"
)

func TestSummarize(t *testing.T) {
	words := Summarize("😀 ok").Words
	if words != 2 {
		t.Errorf("words = %d, want 2", words)
	}
}

func TestMeanLength(t *testing.T) {
	if got := MeanLength(Summarize("ab cdef")); got != 3 {
		t.Errorf("mean = %v, want 3", got)
	}
}

// TestOptInFailure fails only when VIX_FIXTURE_FAIL is set, so the Test
// panel has a failure to show.
func TestOptInFailure(t *testing.T) {
	if os.Getenv("VIX_FIXTURE_FAIL") != "" {
		t.Fatal("VIX_FIXTURE_FAIL is set: this test fails on purpose")
	}
}

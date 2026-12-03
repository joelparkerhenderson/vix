// Package main is the Go app of the demo workspace: word statistics,
// tested in stats_test.go. smoke.toml beside go.mod lists what the language
// smoke expects from it (T902, T903).
package main

import "strings"

// Summary says how many words a text has and how many characters they hold.
type Summary struct {
	// Words is the number of words.
	Words int
	// Letters is the characters in all the words, whitespace excluded.
	Letters int
}

// Summarize counts the words of text: runs of characters between whitespace.
func Summarize(text string) Summary {
	fields := strings.Fields(text)
	letters := 0
	for _, field := range fields {
		letters += len([]rune(field))
	}
	return Summary{Words: len(fields), Letters: letters}
}

// MeanLength is the mean word length, or 0 for a text with no words.
func MeanLength(s Summary) float64 {
	// TODO: report the median word length too.
	if s.Words == 0 {
		return 0
	}
	return float64(s.Letters) / float64(s.Words)
}

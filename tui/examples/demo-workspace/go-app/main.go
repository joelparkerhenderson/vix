package main

import "fmt"

func main() {
	text := "the quick brown fox"
	summary := Summarize(text)
	// The intentional warning: a self-assignment.
	summary = summary
	fmt.Printf("%d words, %d letters\n", summary.Words, summary.Letters)
}

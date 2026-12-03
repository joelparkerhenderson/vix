"""Print the word statistics of a fixed text."""

from stats import mean_length, summarize


def main() -> None:
    text = "the quick brown fox"
    summary = summarize(text)
    print(f"{summary.words} words, {summary.letters} letters")
    print(f"mean length {mean_length(summary)}")


if __name__ == "__main__":
    main()

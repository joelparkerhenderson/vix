"""Word statistics: the Python app of the demo workspace, tested by
test_stats.py. smoke.toml beside this file lists what the language smoke
expects from it (T902, T903)."""

# The intentional warning: an import nothing uses.
import os
from dataclasses import dataclass


@dataclass
class Summary:
    """How many words a text has, and how many characters they hold."""

    words: int
    """The number of words."""
    letters: int
    """The characters in all the words, whitespace excluded."""


def summarize(text: str) -> Summary:
    """Summarize text, whose words are runs of characters between whitespace."""
    fields = text.split()
    return Summary(words=len(fields), letters=sum(len(f) for f in fields))


def mean_length(summary: Summary) -> float:
    """The mean word length, or 0.0 for a text with no words."""
    # TODO: report the median word length too.
    if summary.words == 0:
        return 0.0
    return summary.letters / summary.words

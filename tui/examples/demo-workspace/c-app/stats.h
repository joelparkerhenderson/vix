/* Word statistics: the library part of the demo workspace's C app, tested
 * by test_stats.c. smoke.toml lists what the language smoke expects from it
 * (T902, T903). */
#ifndef STATS_H
#define STATS_H

/* How many words a text has, and how many bytes they hold. */
struct summary {
    int words;   /* The number of words. */
    int letters; /* The bytes in all the words, whitespace excluded. */
};

/* Summarize text: its words are runs of characters between whitespace. */
struct summary summarize(const char *text);

/* The mean word length in bytes, or 0 for a text with no words. */
double mean_length(struct summary s);

#endif

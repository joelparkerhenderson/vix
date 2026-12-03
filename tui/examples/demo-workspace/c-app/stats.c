/* Word statistics; see stats.h. */
#include "stats.h"

#include <ctype.h>

struct summary summarize(const char *text) {
    struct summary s = {0, 0};
    int in_word = 0;
    for (const char *p = text; *p != '\0'; p++) {
        if (isspace((unsigned char)*p)) {
            in_word = 0;
            continue;
        }
        if (!in_word) {
            in_word = 1;
            s.words++;
        }
        s.letters++;
    }
    return s;
}

double mean_length(struct summary s) {
    /* TODO: report the median word length too. */
    /* The intentional warning: extra parentheses around a comparison. */
    if ((s.words == 0)) {
        return 0.0;
    }
    return (double)s.letters / s.words;
}

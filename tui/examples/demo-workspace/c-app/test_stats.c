/* Tests of the word statistics, one CTest test per case (see
 * CMakeLists.txt): `test_stats NAME` runs one case, `test_stats` all of
 * them; a failure prints its line and exits 1. opt_in_failure fails only when
 * VIX_FIXTURE_FAIL is set, so the Test panel has a failure to show. */
#include "stats.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int check(int ok, int line, const char *what) {
    if (!ok) {
        printf("test_stats.c:%d: %s\n", line, what);
    }
    return ok;
}

static int counts_words(void) {
    int words = summarize("😀 ok").words;
    return check(words == 2, __LINE__, "expected 2 words");
}

static int mean_length_of_two_words(void) {
    return check(mean_length(summarize("ab cdef")) == 3.0, __LINE__, "expected a mean of 3");
}

static int opt_in_failure(void) {
    return check(getenv("VIX_FIXTURE_FAIL") == NULL, __LINE__,
                 "VIX_FIXTURE_FAIL is set: this test fails on purpose");
}

int main(int argc, char **argv) {
    static const struct {
        const char *name;
        int (*run)(void);
    } cases[] = {
        {"counts_words", counts_words},
        {"mean_length_of_two_words", mean_length_of_two_words},
        {"opt_in_failure", opt_in_failure},
    };
    int failed = 0;
    for (size_t i = 0; i < sizeof cases / sizeof cases[0]; i++) {
        if (argc > 1 && strcmp(argv[1], cases[i].name) != 0) {
            continue;
        }
        failed += !cases[i].run();
    }
    return failed == 0 ? 0 : 1;
}

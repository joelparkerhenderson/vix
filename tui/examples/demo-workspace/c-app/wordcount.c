/* A tiny word counter: the C half of the demo workspace, kept small so the
 * LSP demo (docs/demos/lsp.tape) can show clangd's hover, go to definition
 * and diagnostics. Build it with: cc -o wordcount wordcount.c */
#include <ctype.h>
#include <stdio.h>

/* Count the words in text: runs of characters between whitespace. */
static int count_words(const char *text) {
    int count = 0;
    int in_word = 0;
    for (const char *p = text; *p != '\0'; p++) {
        if (isspace((unsigned char)*p)) {
            in_word = 0;
        } else if (!in_word) {
            in_word = 1;
            count++;
        }
    }
    return count;
}

int main(void) {
    const char *text = "the quick brown fox jumps over the lazy dog";
    printf("%d words\n", count_words(text));
    return 0;
}

// Word statistics: the TypeScript app of the demo workspace, tested by
// test/stats.test.ts. smoke.toml beside package.json lists what the language
// smoke expects from it (T902, T903).

/** How many words a text has, and how many characters they hold. */
export interface Summary {
  /** The number of words. */
  words: number;
  /** The characters in all the words, whitespace excluded. */
  letters: number;
}

/** Summarize text, whose words are runs of characters between whitespace. */
export function summarize(text: string): Summary {
  const fields = text.split(/\s+/).filter((f) => f.length > 0);
  // The intentional warning: a variable nothing reads.
  const unused = fields.length;
  return { words: fields.length, letters: fields.reduce((n, f) => n + [...f].length, 0) };
}

/** The mean word length, or 0 for a text with no words. */
export function meanLength(summary: Summary): number {
  // TODO: report the median word length too.
  return summary.words === 0 ? 0 : summary.letters / summary.words;
}

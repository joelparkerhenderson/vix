import { meanLength, summarize } from "./stats.ts";

const text = "the quick brown fox";
const summary = summarize(text);
console.log(`${summary.words} words, ${summary.letters} letters`);
console.log(`mean length ${meanLength(summary)}`);

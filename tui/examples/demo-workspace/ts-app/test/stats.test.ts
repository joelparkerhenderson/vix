// Tests of the word statistics. "opt-in failure" fails only when
// VIX_FIXTURE_FAIL is set, so the Test panel has a failure to show.
import assert from "node:assert/strict";
import { test } from "node:test";

import { meanLength, summarize } from "../src/stats.ts";

test("summarize counts words", () => {
  const words = summarize("😀 ok").words;
  assert.equal(words, 2);
});

test("mean length", () => {
  assert.equal(meanLength(summarize("ab cdef")), 3);
});

test("opt-in failure", () => {
  assert.equal(process.env.VIX_FIXTURE_FAIL, undefined, "VIX_FIXTURE_FAIL is set: this test fails on purpose");
});

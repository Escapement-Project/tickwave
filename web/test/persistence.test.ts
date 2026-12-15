// Persistence views' rows, shade and words, the key's, the pointer readout's and the readout's under
// the plot, and the most pixels a fold counts, held to testdata/view/persistence.json's `rows`,
// `shade`, `words`, `readout` and `limits` rows, which the Rust view core's tests read too but for
// the readout's, egui's. The file's other groups are format's and the view core's alone. Then the
// pixel ratio a fold takes under that bound.

import { test } from "node:test";
import assert from "node:assert/strict";
import { foldRatio, keyWords, PIXELS_AT_MOST, readingWords, readoutWords, rows, shade } from "../src/persistence.ts";
import { ratio, runTable } from "./tables.ts";

const ONE = { num: 1, den: 1 };

runTable(
  "persistence",
  {
    rows: (a) => rows(a.digital),
    shade: (a) => shade(a.count, a.folded),
    key_words: (a) => keyWords(a.folded, a.total, a.complete, a.spanned),
    reading_words: (a) => readingWords(a.from_anchor, ratio(a.timebase), a.step ? ratio(a.step) : ONE, a.count, a.folded),
    readout_words: (a) => readoutWords(a.a, a.b, a.selection, ratio(a.timebase), a.step ? ratio(a.step) : ONE),
    pixels_at_most: () => PIXELS_AT_MOST,
  },
  ["rows", "shade", "words", "readout", "limits"],
);

// A grid of `w` by `h` CSS pixels at a ratio, as a fold counts it: its columns by its rows.
const grid = (w: number, h: number) => (r: number) => Math.round(w * r) * Math.round(h * r);

test("a fold takes the page's pixel ratio where its grid is under the bound", () => {
  assert.equal(foldRatio(2, grid(1262, 300)), 2);
  assert.equal(foldRatio(1, grid(1262, 300)), 1);
});

test("a grid past the bound at the page's ratio takes the largest ratio under it, and one pixel row more is past it", () => {
  // 3840 by 1800 CSS pixels at 3 is 62 million; at 1, 6.9 million.
  const pixels = grid(3840, 1800);
  const r = foldRatio(3, pixels);
  assert.ok(r > 1 && r < 3, String(r));
  assert.ok(pixels(r) <= PIXELS_AT_MOST, String(pixels(r)));
  assert.ok(pixels(r * 1.001) > PIXELS_AT_MOST, String(pixels(r * 1.001)));
});

test("a grid past the bound at 1 folds at 1, for the fold to refuse", () => {
  assert.equal(foldRatio(2, grid(8192, 4096)), 1);
});

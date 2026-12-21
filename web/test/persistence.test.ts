// Persistence views' rows, shade and words, the key's, the pointer readout's and the readout's under
// the plot, the most pixels a fold counts and the pixel ratio its grid takes under that bound, and
// where the anchor's rule goes, held to testdata/view/persistence.json's `rows`, `shade`, `words`,
// `readout`, `limits` and `rule` rows, which the Rust view core's tests read too. The file's other
// groups are format's and the view core's alone. Then the window a table shows at a fixed scale.

import { test } from "node:test";
import assert from "node:assert/strict";
import { anchorRule, foldRatio, keyWords, PIXELS_AT_MOST, places, readingWords, readoutWords, rows, shade, unavailableWords, unreadableWords, windowAtScale } from "../src/persistence.ts";
import { ratio, runTable } from "./tables.ts";

const ONE = { num: 1, den: 1 };

runTable(
  "persistence",
  {
    rows: (a) => rows(a.digital, a.unavailable),
    places: (a) => places(a.digital),
    shade: (a) => shade(a.count, a.folded),
    key_words: (a) => keyWords(a.folded, a.total, a.complete, a.spanned),
    unreadable_words: (a) => unreadableWords(a.name),
    unavailable_words: (a) => unavailableWords(a.name),
    reading_words: (a) => readingWords(a.from_anchor, ratio(a.timebase), a.step ? ratio(a.step) : ONE, a.count, a.folded),
    readout_words: (a) => readoutWords(a.a, a.b, a.selection, ratio(a.timebase), a.step ? ratio(a.step) : ONE),
    pixels_at_most: () => PIXELS_AT_MOST,
    fold_ratio: (a) => {
      // A grid of `width` by `height` CSS pixels at a ratio: its columns and its rows.
      const sides = (r: number) => [Math.round(a.width * r), Math.round(a.height * r)];
      return sides(foldRatio(a.dpr, (r) => sides(r)[0] * sides(r)[1]));
    },
    anchor_rule: (a) => anchorRule(a.window[0], a.window[1], a.left, a.right),
  },
  ["rows", "shade", "words", "readout", "limits", "rule"],
);

test("a window at a fixed scale is centred on the anchor where around holds it, slid inside around where it doesn't, and around where around is shorter", () => {
  const at = (start: number, end: number, span: number) => windowAtScale({ start, end }, span);
  assert.deepEqual(at(-300, 300, 300), { start: -150, end: 150 }, "centred");
  // Around wholly after the anchor, and more of it after it than before.
  assert.deepEqual(at(200, 1000, 600), { start: 200, end: 800 });
  assert.deepEqual(at(-5, 10, 14), { start: -5, end: 9 });
  assert.deepEqual(at(-1000, -200, 600), { start: -800, end: -200 }, "wholly before the anchor");
  assert.deepEqual(at(-300, 300, 900), { start: -300, end: 300 }, "around shorter than the span");
});

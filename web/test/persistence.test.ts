// Persistence views' words, the key's and the pointer readout's, held to testdata/view/persistence.json's
// `words` rows, which the Rust view core's tests read too. The file's other groups are format's and
// the view core's alone.

import { keyWords, readingWords } from "../src/persistence.ts";
import { ratio, runTable } from "./tables.ts";

const ONE = { num: 1, den: 1 };

runTable(
  "persistence",
  {
    key_words: (a) => keyWords(a.folded, a.total, a.complete, a.spanned),
    reading_words: (a) => readingWords(a.from_anchor, ratio(a.timebase), a.step ? ratio(a.step) : ONE, a.count, a.folded),
  },
  ["words"],
);

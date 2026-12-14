// What the viewer says of an item's end the recording doesn't hold, from testdata/view/ends.json,
// which present's tests read too.

import type { Cut } from "../src/decode/protocol.ts";
import { CUT_WORDS, LEGACY_ENDS } from "../src/elements/ends.ts";
import { runTable } from "./tables.ts";

runTable("ends", {
  cut_label: (a) => CUT_WORDS[a.cut as Cut],
  legacy_ends: () => LEGACY_ENDS,
});

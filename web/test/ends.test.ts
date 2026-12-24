// What the viewer says of an item's end that its decoder didn't see, from testdata/view/ends.json,
// which present's tests read too.

import type { Cut } from "../src/decode/protocol.ts";
import { CUT_WORDS } from "../src/elements/ends.ts";
import { runTable } from "./tables.ts";

runTable("ends", {
  cut_label: (a) => CUT_WORDS[a.cut as Cut],
});

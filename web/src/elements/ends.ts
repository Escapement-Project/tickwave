// What the viewer says of an item's end the recording doesn't hold: a cut's words, by the boundary
// that made it. Held to testdata/view/ends.json, as crates/present's `cut_label` is.

import type { Cut } from "../decode/protocol.ts";

/** A cut's words, by its boundary. */
export const CUT_WORDS: Readonly<Record<Cut, string>> = {
  gap: "end not recorded (gap)",
  "recording-end": "end not recorded (recording ended)",
};

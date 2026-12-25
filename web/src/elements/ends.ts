// What the viewer says of an item's end that its decoder didn't see: a cut's words, by what made
// it. Held to testdata/view/ends.json, as crates/present's `cut_label` is.

import type { Cut } from "../decode/protocol.ts";

/** A cut's words, by what made it. */
export const CUT_WORDS: Readonly<Record<Cut, string>> = {
  gap: "end not recorded (gap)",
  "recording-end": "end not recorded (recording ended)",
  "too-dense": "end not decoded (too many edges)",
};

// What the viewer says of an item's end the recording doesn't hold: a cut's words, by the boundary
// that made it, and the note on a decoder older than contract 1.2. Held to testdata/view/ends.json,
// as crates/present's `cut_label` and `LEGACY_ENDS` are.

import type { Cut } from "../decode/protocol.ts";

/** A cut's words, by its boundary. */
export const CUT_WORDS: Readonly<Record<Cut, string>> = {
  gap: "end not recorded (gap)",
  "recording-end": "end not recorded (recording ended)",
};

/** The note on an item, or an analysis, whose chain has a decoder older than contract 1.2: it may
 * give a recording boundary as an item's end. */
export const LEGACY_ENDS = "This decoder may use a recording boundary as an item's end.";

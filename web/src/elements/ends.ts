// What the viewer says of an item's end that its decoder didn't see: a cut's words, by what made
// it. Held to testdata/view/ends.json, as crates/present's `cut_label` is.

import type { Cut } from "../decode/protocol.ts";
import { type Marked, trMark } from "../tr.ts";

/** A cut's words, by what made it. */
export const CUT_WORDS: Readonly<Record<Cut, Marked>> = {
  gap: trMark("end not recorded (gap)"),
  "recording-end": trMark("end not recorded (recording ended)"),
  "too-dense": trMark("end not decoded (too many edges)"),
};

// The shaping editor's rules from testdata/view/shape.json, which the Rust view core's tests read
// too. A span is `[from, to]` there.

import { heldKeep, keyStep, snap, type Span } from "../src/shape-rules.ts";
import { runTable } from "./tables.ts";

const span = ([from, to]: [number, number]): Span => ({ from, to });

runTable("shape", {
  snap: (a) => snap(a.moving, a.others, a.by, span(a.window), a.reach),
  held_keep: (a) => {
    const kept = heldKeep(span(a.keep), span(a.data));
    return kept && [kept.from, kept.to];
  },
  key_step: (a) => keyStep(a.per_px, a.shift),
});

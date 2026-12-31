// The shaping editor's rules from testdata/view/shape.json, which the Rust view core's tests read
// too. A span is `[from, to]` there.

import { alignedBy, gripLabel, heldKeep, keyStep, movedWith, onSourceTicks, snap, type Span } from "../src/shape-rules.ts";
import { ratio, runTable } from "./tables.ts";

const span = ([from, to]: [number, number]): Span => ({ from, to });

runTable("shape", {
  snap: (a) => snap(a.moving, a.others, a.by, span(a.window), a.reach),
  held_keep: (a) => {
    const kept = heldKeep(span(a.keep), span(a.data));
    return kept && [kept.from, kept.to];
  },
  key_step: (a) => keyStep(a.per_px, a.shift, a.step ? ratio(a.step) : undefined),
  on_source_ticks: (a) => onSourceTicks(a.ticks, ratio(a.step)),
  grip_label: (a) => gripLabel(a.name, a.moved, ratio(a.timebase), ratio(a.step), a.group),
  aligned_by: (a) => alignedBy(a.aligned, ratio(a.timebase), ratio(a.step), a.snapped ? "on an edge" : null),
  moved_with: (a) => movedWith(a.channels, a.measure ?? undefined, new Map(Object.entries(a.moves))),
});

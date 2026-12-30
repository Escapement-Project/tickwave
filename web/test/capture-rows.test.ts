// What a capture that isn't saved says at its rows, and how the ends of what is kept move, from
// testdata/view/capture-rows.json.

import { edgesSaid, keptSaid, movedSaid } from "../../site/capture.ts";
import { endMoved, movedBy } from "../src/shape-rules.ts";
import { runTable } from "./tables.ts";

const ratio = ([num, den]: [number, number]) => ({ num, den });
const span = ([from, to]: [number, number]) => ({ from, to });

runTable("capture-rows", {
  edges_said: (a) => edgesSaid(a.count),
  kept_said: (a) => keptSaid(a.taken, a.of),
  moved_said: (a) => movedSaid(a.ticks, a.timebase),
  moved_by: (a) => movedBy(a.moved, ratio(a.timebase), ratio(a.step), a.snapped ? "on an edge" : null),
  end_moved: (a) => {
    const { from, to } = endMoved(a.side, span(a.keep), a.edge, a.to);
    return [from, to];
  },
});

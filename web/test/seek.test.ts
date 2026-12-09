// The look past the window for a selected decoded item's previous or next of its kind, from
// testdata/view/seek.json, which egui's decode view's planner is held to too.

import { Seek, type Counted, type SeekRow, type SeekStep } from "../src/decode/seek.ts";
import { runTable } from "./tables.ts";

runTable("seek", {
  seek: (a) => {
    const seek = new Seek(a.which, { start: a.from[0], end: a.from[1] }, a.length, a.selected);
    const stretches: (Counted | null)[] = [...(a.stretches ?? [])];
    const counted: boolean[] = [...(a.counted ?? [])];
    const lists: SeekRow[][] = [...(a.lists ?? [])];
    const asked: number[] = [];
    const shown: [number, number][] = [];
    for (let step: SeekStep = seek.begin(); ; ) {
      if ("none" in step) return { asked, asks: asked.length, shown, moves: seek.moves, none: [step.start, step.end] };
      if ("found" in step) return { asked, asks: asked.length, shown, moves: seek.moves, found: step.found, window: [step.start, step.end] };
      if (step.ask === "stretch") {
        asked.push(step.at);
        step = seek.stretched(stretches.shift() ?? null);
      } else if (step.ask === "show") {
        shown.push([step.start, step.end]);
        step = seek.shown(counted.shift() ?? false);
      } else {
        step = seek.listed(lists.shift() ?? []);
      }
    }
  },
});

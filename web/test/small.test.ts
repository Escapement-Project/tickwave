// The stretch of time the small traces beside a list's rows share, from testdata/view/stretch.json,
// which crates/present is held to too.

import { stretchOf } from "../src/render/small.ts";
import { runTable } from "./tables.ts";

runTable("stretch", {
  stretch: (a) => {
    const lengths = (a.lengths as [number, number | null][]).flatMap(([rows, length]) => Array<number | null>(rows).fill(length));
    const [before, length] = stretchOf(lengths, a.whole);
    return { before, length };
  },
});

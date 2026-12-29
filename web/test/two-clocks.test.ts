// A recording of a merge held at one place and stretched from another, from testdata/view/two-clocks.json.

import { test } from "node:test";
import assert from "node:assert/strict";
import { ALIKE, alike, driftText, placeOf, stretched, tickAt, type Lie } from "../src/two-clocks.ts";
import { ratio, runTable } from "./tables.ts";

const lie = ([align, stretch]: [number, [number, number]]): Lie => ({ align, stretch: ratio(stretch) });

runTable("two-clocks", {
  stretched: (a) => {
    const { align, stretch } = stretched(lie(a.lie), a.pin, a.at, a.to, a.term);
    return [align, [stretch.num, stretch.den]];
  },
  place: (a) => placeOf(lie(a.lie), a.tick),
  tick: (a) => tickAt(lie(a.lie), a.at),
  drift: (a) => driftText(ratio(a.stretch)),
});

test("let go, a recording's clock runs alike again, and the tick it was held at stays", () => {
  const was: Lie = { align: 187_312_300, stretch: { num: 1_000_038, den: 1_000_000 } };
  const now = alike(was, 22_687_700);
  assert.deepEqual(now.stretch, ALIKE);
  assert.equal(placeOf(now, 22_687_700), placeOf(was, 22_687_700));
});

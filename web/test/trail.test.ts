// The windows a view goes back and forward to, held to testdata/view/trail.json as the native
// viewer's are.

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { PLACES_AT_MOST, RESTS, Trail } from "../src/trail.ts";

const table = JSON.parse(readFileSync(new URL("../../testdata/view/trail.json", import.meta.url), "utf8"));

test("a place is as the table counts it", () => {
  assert.deepEqual([RESTS, PLACES_AT_MOST], [table.rests, table.most]);
});

for (const { name, steps } of table.cases) {
  test(name, () => {
    const trail = new Trail();
    const went = (w: { start: number; end: number } | null) => w && [w.start, w.end];
    for (const [what, ...rest] of steps) {
      const window = { start: rest[0], end: rest[1] };
      const at = JSON.stringify([what, ...rest]);
      if (what === "shows") {
        trail.shows(window, rest[2]);
        assert.deepEqual(trail.leads, rest[3], at);
      } else if (what === "follows") {
        trail.follows(window);
        assert.deepEqual(trail.leads, rest[2], at);
      } else assert.deepEqual(went(what === "back" ? trail.back() : trail.forward()), rest[0], at);
    }
  });
}

test("the places behind are the last ones", () => {
  const trail = new Trail();
  for (let k = 0; k < 100; k++) trail.shows({ start: k, end: k + 10 }, k * 1000);
  const back: number[] = [];
  for (let w = trail.back(); w; w = trail.back()) back.push(w.start);
  assert.deepEqual(back, Array.from({ length: 60 }, (_, i) => 98 - i));
});

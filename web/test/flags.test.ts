// Where the flags of a view's cursors stand over a plot 1,000 px wide, each 130 px wide, with the
// time between them 80 px wide. Expected values are worked by hand.

import { test } from "node:test";
import assert from "node:assert/strict";
import { placeFlags } from "../src/elements/flags.ts";

const place = (a: number | null, b: number | null, room = 1000) => placeFlags(a, b, room, 130, 80);
const lefts = (p: ReturnType<typeof place>) => [p.a?.left ?? null, p.b?.left ?? null, p.between];

test("a flag alone stands after its rule, and before it where it has no room there", () => {
  assert.deepEqual(lefts(place(300, null)), [300, null, null]);
  assert.deepEqual(lefts(place(870, null)), [870, null, null]);
  assert.deepEqual(lefts(place(871, null)), [742, null, null]);
});

test("two stand outside what lies between them, with its length in the middle, whichever comes first", () => {
  assert.deepEqual(lefts(place(300, 600)), [171, 600, (301 + 600 - 80) / 2]);
  assert.deepEqual(lefts(place(600, 300)), [600, 171, (301 + 600 - 80) / 2]);
});

test("the length goes after the flags where it has no room between them, then before them, then nowhere", () => {
  assert.equal(place(300, 390).between, 390 + 130 + 8);
  assert.equal(place(300, 397).between, (301 + 397 - 80) / 2);
  assert.equal(place(860, 870).between, 731 - 8 - 80);
  assert.equal(placeFlags(100, 110, 300, 130, 80).between, null);
});

test("a cursor out of sight leaves its flag at that edge, wider by an arrow", () => {
  assert.deepEqual(place(-5, 400).a, { left: 0, width: 140, past: "left" });
  assert.deepEqual(place(400, 1001).b, { left: 860, width: 140, past: "right" });
  assert.deepEqual(place(1001, null).a, { left: 860, width: 140, past: "right" });
});

test("two flags never cover each other, wherever their cursors are", () => {
  for (const room of [300, 1000]) {
    for (const [a, b] of [[0, 0], [5, 9], [0, room], [-50, -20], [room + 1, room + 9], [room - 3, room], [-1, 20], [room - 20, room + 1], [140, 150]]) {
      for (const p of [place(a, b, room), place(b, a, room)]) {
        const [first, last] = [p.a!, p.b!].sort((x, y) => x.left - y.left);
        assert.ok(first.left >= 0 && first.left + first.width < last.left && last.left + last.width <= room, `${a} and ${b} of ${room}: ${JSON.stringify([first, last])}`);
      }
    }
  }
  // Both at one tick, A's comes first.
  assert.ok(place(500, 500).a!.left < place(500, 500).b!.left);
});

// Where the flags of a view's cursors stand over a plot 1,000 px wide, each 130 px wide, with what
// goes beside them 80 px wide, or less in its other forms. Expected values are worked by hand.

import { test } from "node:test";
import assert from "node:assert/strict";
import { placeFlags } from "../src/elements/flags.ts";

const place = (a: number | null, b: number | null, room = 1000) => placeFlags(a, b, room, 130, [80]);
const lefts = (p: ReturnType<typeof place>) => [p.a?.left ?? null, p.b?.left ?? null, p.beside?.left ?? null];

test("a flag alone stands after its rule, and before it where it has no room there, with what goes beside it after it, or else before", () => {
  assert.deepEqual(lefts(place(300, null)), [300, null, 300 + 130 + 8]);
  assert.deepEqual(lefts(place(782, null)), [782, null, 782 + 130 + 8]);
  assert.deepEqual(lefts(place(783, null)), [783, null, 783 - 8 - 80]);
  assert.deepEqual(lefts(place(870, null)), [870, null, 870 - 8 - 80]);
  assert.deepEqual(lefts(place(871, null)), [742, null, 742 + 130 + 8]);
  assert.deepEqual(lefts(place(null, 300)), [null, 300, 300 + 130 + 8]);
  assert.equal(placeFlags(60, null, 230, 130, [80, 20]).beside?.form, 1, "a smaller form of it, where the whole has room on neither side");
  assert.deepEqual(lefts(place(null, null)), [null, null, null]);
});

test("two stand outside what lies between them, with what goes beside them in the middle, whichever comes first", () => {
  assert.deepEqual(lefts(place(300, 600)), [171, 600, (301 + 600 - 80) / 2]);
  assert.deepEqual(lefts(place(600, 300)), [600, 171, (301 + 600 - 80) / 2]);
});

test("what goes beside the flags stands after them where it has no room between them, then before them, then nowhere", () => {
  assert.equal(place(300, 390).beside?.left, 390 + 130 + 8);
  assert.equal(place(300, 397).beside?.left, (301 + 397 - 80) / 2);
  assert.equal(place(860, 870).beside?.left, 731 - 8 - 80);
  assert.equal(placeFlags(100, 110, 300, 130, [80]).beside, null);
});

test("the first form with room anywhere is the one shown, wherever a smaller one would fit", () => {
  const forms = (a: number, b: number, room = 1000) => placeFlags(a, b, room, 130, [400, 200, 90, 20]).beside;
  assert.deepEqual(forms(300, 310), { left: 310 + 130 + 8, form: 0 }, "after them, though marks alone would go before them");
  assert.deepEqual(forms(400, 600), { left: 600 + 130 + 8, form: 1 }, "the widest has room on neither side of the flags");
  assert.deepEqual(forms(0, 145, 400), { left: 145 + 130 + 8, form: 2 });
  assert.equal(forms(100, 110, 280), null);
});

test("between a finger's flags, whose buttons have room around their marks, less lies before what goes beside them", () => {
  const finger = (a: number, b: number | null, room: number) => placeFlags(a, b, room, 130, [80], 2).beside?.left ?? null;
  assert.equal(finger(100, null, 1000), 100 + 130 + 2);
  // 84 px between the two: no room for a mouse's.
  assert.equal(finger(140, 225, 400), (141 + 225 - 80) / 2);
  assert.equal(place(140, 225, 400).beside, null);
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

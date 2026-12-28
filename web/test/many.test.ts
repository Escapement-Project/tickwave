// The stretch a press on the drawing of a list too long to hold takes: as long as a list holds,
// about the place pressed.

import { strict as assert } from "node:assert";
import { test } from "node:test";
import { fitting } from "../src/search.ts";

const held = (columns: number[], [from, to]: [number, number]) => columns.slice(from, to).reduce((a, b) => a + b, 0);

test("the stretch grows to both sides of the column pressed, while it holds no more than a list does", () => {
  const even = Array<number>(100).fill(10);
  const [from, to] = fitting(even, 50, 200);
  assert.equal(held(even, [from, to]), 200);
  assert.ok(from < 50 && to > 51, `${from} to ${to} stands about 50`);
  // At an end it takes the room the other side has.
  assert.deepEqual(fitting(even, 0, 200), [0, 20]);
  assert.deepEqual(fitting(even, 99, 200), [80, 100]);
});

test("a burst it can't hold ends the stretch on that side alone", () => {
  const columns = [1, 1, 1, 500, 1, 1, 1, 1];
  assert.deepEqual(fitting(columns, 5, 100), [4, 8]);
  // Pressed itself, the burst's column is taken however many it holds.
  assert.deepEqual(fitting(columns, 3, 100), [3, 4]);
});

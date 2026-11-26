// Where the reading at the pointer goes (src/placement.ts): beside its row toward the rows' middle,
// on one line where its lines don't fit, over the time axis in a plot of one short row, and inside
// a tall row beside the pointer, clear of what it draws, or beside it where nothing is clear;
// always inside what is on screen. A plot 0 to 1,000 across, its rows from 20 down, each case's
// numbers worked by hand.

import { test } from "node:test";
import assert from "node:assert/strict";
import { CURSOR, GAP, place, tall, type Where } from "../src/placement.ts";

/** Four 30 px rows from 20 to 140, the axis from 142 to 166, all of it on screen; a reading
 * 100 by 50 on its lines, 300 by 20 on one, under the pointer at x 500. */
function where(row: number, more: Partial<Where> = {}): Where {
  return {
    size: { w: 100, h: 50 },
    one: () => ({ w: 300, h: 20 }),
    pointer: { x: 500, y: 20 + 30 * row + 15 },
    row: { top: 20 + 30 * row, height: 30 },
    tall: false,
    rows: { top: 20, bottom: 140, count: 4 },
    plot: { left: 40, right: 1000, height: 166 },
    axis: { top: 142, bottom: 166 },
    visible: { left: 0, top: 0, right: 1000, bottom: 166 },
    under: 500,
    trace: () => [],
    ...more,
  };
}

test("a row in the upper half reads under it, one in the lower half over it, centred under the pointer", () => {
  // Row 1, 50 to 80, its middle 65 over the rows' 80: under, at 80 + 6.
  assert.deepEqual(place(where(1)), { x: 450, y: 86, one: false });
  // Row 2, 80 to 110: over, at 80 - 6 - 50.
  assert.deepEqual(place(where(2)), { x: 450, y: 24, one: false });
});

test("where the side toward the middle has no room on screen, the other side; where neither has, one line", () => {
  // Row 1 with only 0 to 120 on screen: no room under it (86 + 50 > 120), so over it: 50 - 56 is
  // off the top too, so one line under it, 80 + 6 + 20 inside.
  const visible = { left: 0, top: 0, right: 1000, bottom: 120 };
  assert.deepEqual(place(where(1, { visible })), { x: 350, y: 86, one: true });
  // From 30 down on screen, row 2 has no room over it (24 < 30): under it, 110 + 6.
  assert.deepEqual(place(where(2, { visible: { left: 0, top: 30, right: 1000, bottom: 166 } })), { x: 450, y: 116, one: false });
});

test("a reading of no marked pulse sits beside the pointer's x: to its left, the right where the left has no room", () => {
  // Row 1, under it at 86; the pointer at 500: to its left the reading starts at 500 - 10 - 6 - 100.
  assert.deepEqual(place(where(1, { under: null })), { x: 384, y: 86, one: false });
  // On screen from 420 only: to its right, at 500 + 10 + 6.
  assert.deepEqual(place(where(1, { under: null, visible: { left: 420, top: 0, right: 1000, bottom: 166 } })), { x: 516, y: 86, one: false });
  // On one line, 300 wide, where its lines don't fit under the row: 500 - 16 - 300.
  assert.deepEqual(place(where(1, { under: null, visible: { left: 0, top: 0, right: 1000, bottom: 120 } })), { x: 184, y: 86, one: true });
  // Over the time axis in a plot of one short row, the same.
  const axis = where(0, { under: null, rows: { top: 20, bottom: 50, count: 1 }, plot: { left: 40, right: 1000, height: 76 }, axis: { top: 52, bottom: 76 } });
  assert.deepEqual(place(axis), { x: 184, y: 54, one: true });
});

test("held to the plot's width, the reading's middle under the pulse where it can be", () => {
  assert.deepEqual(place(where(1, { under: 60 })), { x: 40, y: 86, one: false });
  assert.deepEqual(place(where(1, { under: 990 })), { x: 900, y: 86, one: false });
});

test("held to what is on screen across, where the plot runs past the screen's edge", () => {
  // The plot on screen to 520 only: under the pulse at 500 the reading would end at 550.
  assert.deepEqual(place(where(1, { visible: { left: 0, top: 0, right: 520, bottom: 166 } })), { x: 420, y: 86, one: false });
});

test("a plot of one short row reads over the time axis, on one line", () => {
  // One row, 20 to 50, in a plot 76 tall, its axis from 52: no room for 50 + 6 above or below it.
  const w = where(0, { rows: { top: 20, bottom: 50, count: 1 }, plot: { left: 40, right: 1000, height: 76 }, axis: { top: 52, bottom: 76 } });
  assert.deepEqual(place(w), { x: 350, y: 54, one: true });
});

test("inside a tall row, beside the pointer at its height, the nearer side clear of the trace", () => {
  // A row from 20 to 320; the pointer at (500, 170). To its left the reading would start at
  // 500 - 10 - 6 - 100 = 384, to its right at 516; at its height, 145 to 195.
  const base = { row: { top: 20, height: 300 }, rows: { top: 20, bottom: 320, count: 1 }, plot: { left: 40, right: 1000, height: 346 }, axis: { top: 322, bottom: 346 }, visible: { left: 0, top: 0, right: 1000, bottom: 346 }, tall: true, pointer: { x: 500, y: 170 } };
  assert.deepEqual(place(where(0, base)), { x: 384, y: 145, one: false });
  // The trace crosses 130 to 210 left of the pointer and keeps under 100 right of it: the right,
  // at the pointer's height, is nearer than the left's clear place.
  const trace = (x0: number) => (x0 < 500 ? [[130, 210] as const] : [[60, 100] as const]);
  assert.deepEqual(place(where(0, { ...base, trace })), { x: 516, y: 145, one: false });
  // The trace crosses the pointer's height on both sides, from 100 to 160: moved to the nearest
  // place clear of it, 2 px a step from 145, down to 167 past 160 + 6 rather than up to 43 short
  // of 100 - 6 - 50.
  const both = () => [[100, 160] as const];
  assert.deepEqual(place(where(0, { ...base, trace: both })), { x: 384, y: 167, one: false });
  // The part of the row on screen ends at 200: the reading stays inside it.
  const scrolled = { ...base, visible: { left: 0, top: 0, right: 1000, bottom: 200 }, pointer: { x: 500, y: 190 } };
  assert.deepEqual(place(where(0, scrolled)), { x: 384, y: 200 - GAP - 50, one: false });
  assert.equal(CURSOR + GAP, 16);
});

test("in a tall row with no place clear of what it draws on either side, beside the row", () => {
  // A row from 20 to 320 over another to 400; the trace fills it at every x. Under it, toward the
  // rows' middle (170 over 210), at 320 + 6.
  const fill = () => [[20, 320] as const];
  const base = { row: { top: 20, height: 300 }, rows: { top: 20, bottom: 400, count: 2 }, plot: { left: 40, right: 1000, height: 426 }, axis: { top: 402, bottom: 426 }, visible: { left: 0, top: 0, right: 1000, bottom: 426 }, tall: true, pointer: { x: 500, y: 170 }, trace: fill };
  assert.deepEqual(place(where(0, base)), { x: 450, y: 326, one: false });
  // The row alone, the time axis under it, no room above or below for the reading: over the axis,
  // on one line.
  const alone = { ...base, rows: { top: 20, bottom: 320, count: 1 }, plot: { left: 40, right: 1000, height: 346 }, axis: { top: 322, bottom: 346 }, visible: { left: 0, top: 0, right: 1000, bottom: 346 } };
  assert.deepEqual(place(where(0, alone)), { x: 350, y: 324, one: true });
});

test("in a tall row running off screen to the left, beside the pointer on the side on screen", () => {
  // On screen from 400: to the pointer's left the reading would start at 384, off screen.
  const base = { row: { top: 20, height: 300 }, rows: { top: 20, bottom: 320, count: 1 }, plot: { left: 40, right: 1000, height: 346 }, axis: { top: 322, bottom: 346 }, visible: { left: 400, top: 0, right: 1000, bottom: 346 }, tall: true, pointer: { x: 500, y: 170 } };
  assert.deepEqual(place(where(0, base)), { x: 516, y: 145, one: false });
});

test("a row is tall at three times its tallest reading's height, of either kind", () => {
  assert.equal(tall(150, 50), true);
  assert.equal(tall(149, 50), false);
});

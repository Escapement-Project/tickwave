// Where the reading at the pointer goes (src/placement.ts): beside its row toward the rows' middle,
// on one line over the time axis where its lines don't fit, or beside the row with the axis off
// screen, and inside
// a tall row beside the pointer, clear of what it draws, or beside it where nothing is clear;
// always inside what is on screen. A plot 0 to 1,000 across, its rows from 20 down, each case's
// numbers worked by hand.

import { test } from "node:test";
import assert from "node:assert/strict";
import { CURSOR, GAP, clearOf, place, tall, type Where } from "../src/placement.ts";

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

test("a reading with no room beside its row, in a plot of a few, goes over the time axis on one line and covers no row", () => {
  // Two rows, 20 to 50 and 50 to 80, the axis from 82 to 106, all on screen: under the first,
  // 56 + 50 is over the plot's 104, and over it is off the top. On one line under it, it would
  // cover the second.
  const two = { rows: { top: 20, bottom: 80, count: 2 }, plot: { left: 40, right: 1000, height: 104 }, axis: { top: 82, bottom: 104 }, visible: { left: 0, top: 0, right: 1000, bottom: 104 } };
  for (const row of [0, 1]) assert.deepEqual(place(where(row, two)), { x: 350, y: 83, one: true });
  // The axis cut by the foot of the screen: beside the row.
  assert.deepEqual(place(where(0, { ...two, visible: { left: 0, top: 0, right: 1000, bottom: 100 } })), { x: 350, y: 56, one: true });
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
  // A trace across 169 to 171 blocks 113 to 177 (169 - 6 - 50 to 171 + 6): from 145, 111 and 179 are
  // as near, 34 px each way, and the one above is taken.
  const tie = () => [[169, 171] as const];
  assert.deepEqual(place(where(0, { ...base, trace: tie })), { x: 384, y: 111, one: false });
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

test("a place is clear of the spans merged as it is of each span tried: random spans, ends that meet, and one out of order", () => {
  // A small linear congruential generator, so each run tries the same cases.
  let seed = 7;
  const next = () => (seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648;
  const each = (spans: readonly (readonly [number, number])[], h: number) => (y: number) => spans.every(([a, b]) => y > b + GAP || y + h < a - GAP);
  let blocked = 0;
  for (let c = 0; c < 400; c++) {
    const n = Math.floor(next() * 40);
    const spans: [number, number][] = [];
    for (let k = 0; k < n; k++) {
      // Quarter pixels, as a trace's spans land, some on one point, some meeting the last.
      const a = Math.round(next() * 1600) / 4;
      const b = next() < 0.3 ? a : a + Math.round(next() * 160) / 4;
      spans.push(k > 0 && next() < 0.2 ? [spans[k - 1][1], b + spans[k - 1][1] - a] : [a, b]);
    }
    if (c % 50 === 0) spans.push([Number.NaN, 10]);
    if (c % 70 === 0) spans.push([30, 20]);
    const h = 10 + Math.round(next() * 160) / 4;
    const [fast, slow] = [clearOf(spans, h), each(spans, h)];
    for (let y = -60; y <= 460; y += 0.75) {
      assert.equal(fast(y), slow(y), `case ${c}, y ${y}, h ${h}: ${JSON.stringify(spans)}`);
      if (!slow(y)) blocked++;
    }
  }
  // Most places tried are blocked by some span: the cases aren't empty.
  assert.ok(blocked > 100_000, `${blocked} blocked`);
});

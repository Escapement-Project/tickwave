// The strip over a view's time axis: how tall its columns stand, where the window's piece and the
// marks go. Expected values are worked by hand.

import { test } from "node:test";
import assert from "node:assert/strict";
import type { Palette } from "../src/palette.ts";
import { columnsOf, drawStripMarks, heights, LEAST, pieceOf, type Marks } from "../src/render/whole.ts";
import { countOf } from "../src/render/shade.ts";
import type { DigitalTile } from "../src/render/track.ts";
import { context, type Drawn } from "./plot-stub.ts";

const COUNTS = Array.from({ length: 20 }, (_, d) => countOf(d));

/** A level of `bucket` ticks from 0 with `edges` in its buckets, few enough that a density stands
 * for just so many. */
const level = (bucket: number, edges: number[]): DigitalTile => {
  const density = edges.map((n) => COUNTS.indexOf(n));
  assert.ok(!density.includes(-1));
  const data = { kind: "digital", start: 0, bucket, density: Uint8Array.from(density), duty: new Uint8Array(edges.length).fill(7) } as const;
  return { kind: "digital-overview", start: 0, end: bucket * edges.length, asked: bucket, data };
};

const edgesAt = (...ticks: number[]): DigitalTile => ({ kind: "edges", start: 0, end: 1000, data: { level: 0, ticks: Float64Array.from(ticks) } });

const near = (got: ArrayLike<number>, want: number[]) => {
  assert.equal(got.length, want.length);
  want.forEach((w, i) => assert.ok(Math.abs(got[i] - w) < 1e-9, `${i}: ${got[i]}, not ${w}`));
};

test("a column stands as tall as the logarithm of its edges on every channel, against the busiest", () => {
  const whole = { start: 0, end: 400 };
  // 3 and 4 edges in the first column: 7 is the most, log2(8) = 3.
  near(heights([level(100, [3, 1, 0, 0]), level(100, [4, 0, 1, 0])], whole, 4), [1, 1 / 3, 1 / 3, 0]);
  near(heights([], whole, 2), [0, 0]);
  near(heights([level(100, [0, 0, 0, 0])], whole, 4), [0, 0, 0, 0]);
});

test("a bucket wider than a column shares its edges among those it covers", () => {
  // Six edges over two columns, three in each, and none in the other two.
  near(heights([level(200, [6, 0])], { start: 0, end: 400 }, 4), [1, 1, 0, 0]);
});

test("edges count in the columns they stand in, a pulse apart from the next, beside another channel's buckets", () => {
  const whole = { start: 100, end: 500 };
  // 100 and 199 in the first column, 200 in the second, none in the third, 499 in the last. Those
  // before the strip and at its end are in none.
  near(heights([edgesAt(50, 100, 199, 200, 499, 500)], whole, 4), [1, 1 / Math.log2(3), 0, 1 / Math.log2(3)]);
  // With 2 more in each of the first two: 4, 3, 0 and 1.
  near(heights([edgesAt(100, 199, 200, 499), level(300, [6, 0])], whole, 4), [1, 2 / Math.log2(5), 0, 1 / Math.log2(5)]);
});

test("the window's piece lies over it, no narrower than it can be held by and inside the strip", () => {
  const whole = { start: 1000, end: 11_000 };
  const at = (start: number, end: number) => pieceOf({ start, end }, whole, 1000);
  assert.deepEqual(at(3000, 5000), [200, 400]);
  assert.deepEqual(at(1000, 11_000), [0, 1000]);
  // 1 tick, a tenth of a px: about its middle, and at the ends as far in as it takes.
  assert.deepEqual(at(6000, 6000), [500 - LEAST / 2, 500 + LEAST / 2]);
  assert.deepEqual(at(1000, 1001), [0, LEAST]);
  assert.deepEqual(at(10_999, 11_000), [1000 - LEAST, 1000]);
});

test("two errors in one column are one mark, and one at the very end is in the last", () => {
  const whole = { start: 0, end: 1000 };
  assert.deepEqual(columnsOf([[0, 10, 1000], [1, 9, 500]], whole, 100).sort((a, b) => a - b), [0, 1, 50, 99]);
});

const palette = { ink: "ink", rule: "rule", faultFill: "fault" } as unknown as Palette;
const NONE: Marks = { errors: [], searched: null, listed: null, picked: null, selection: null, cursors: { a: null, b: null } };

/** What the marks `m` draw on a strip 100 by 40 over 1,000 ticks. */
function marked(m: Partial<Marks>): Required<Pick<Drawn, "rects" | "clips">> & { hatched: boolean } {
  const drawn = { texts: [], strokes: [], rects: [], clips: [] } satisfies Drawn;
  drawStripMarks(context(drawn), palette, { ...NONE, ...m }, { start: 0, end: 1000 }, 100, 40);
  return { ...drawn, hatched: drawn.strokes.length > 0 };
}

test("errors stand along the foot in the fault colour, and what is selected hangs from the top, taller", () => {
  const { rects, hatched } = marked({ errors: [[250]], picked: 700 });
  assert.deepEqual(rects, [
    { style: "fault", x: 24, y: 34, w: 3, h: 6 },
    { style: "ink", x: 68.5, y: 0, w: 3, h: 13 },
  ]);
  assert.ok(!hatched, "all of it is searched");
});

test("what isn't searched for errors yet is hatched from where the search has come", () => {
  const { clips, hatched } = marked({ searched: 600 });
  assert.ok(hatched);
  assert.deepEqual(clips, [[{ x: 60, w: 40 }]]);
  assert.ok(!marked({ searched: 1000 }).hatched, "the search is at the end");
});

test("a selection's span lies along the top, and each cursor is a dashed line", () => {
  const { rects } = marked({ selection: { start: 100, end: 300 }, cursors: { a: 500, b: null } });
  assert.deepEqual(rects[0], { style: "ink", x: 10, y: 0, w: 20, h: 3 });
  assert.deepEqual(rects.slice(1).map((r) => [r.x, r.y, r.w, r.h]), [0, 5, 10, 15, 20, 25, 30, 35].map((y) => [49.5, y, 1, 3]));
});

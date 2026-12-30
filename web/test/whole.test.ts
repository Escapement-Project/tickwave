// The strip over a view's time axis: how tall its columns stand, where the window's piece and the
// marks go. Expected values are worked by hand.

import { test } from "node:test";
import assert from "node:assert/strict";
import type { Palette } from "../src/palette.ts";
import { columnsOf, drawStripMarks, drawWhole, heights, LEAST, pieceOf, type Line, type Marks } from "../src/render/whole.ts";
import { countOf } from "../src/render/shade.ts";
import type { AnalogTile, DigitalTile } from "../src/render/track.ts";
import type { AnalogChannel } from "../src/source.ts";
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

/** What an analog channel of 0 to 4 V with `values`, a sample every `period` ticks from 0, draws on a
 * strip 100 by 40 over 1,000 ticks: each line as its points, "x,y". */
function lined(period: number, values: number[], more: Partial<AnalogChannel> = {}): string[] {
  const channel: AnalogChannel = { kind: "analog", name: "V", unit: "V", end: 1000, first: 0, period: { num: period, den: 1 }, count: values.length, resolution: null, ...more };
  const tile: AnalogTile = { kind: "samples", start: 0, end: 1000, data: { first: 0, values: Float64Array.from(values) } };
  const lines: string[][] = [];
  const at = (x: number, y: number) => `${+x.toFixed(3)},${+y.toFixed(3)}`;
  const ctx = Object.assign(context({ texts: [], strokes: [] }), {
    moveTo: (x: number, y: number) => void lines.push([at(x, y)]),
    lineTo: (x: number, y: number) => void lines.at(-1)!.push(at(x, y)),
  });
  const line: Line = { channel, tile, range: { lo: 0, hi: 4 } };
  drawWhole(ctx, palette, { start: 0, end: 1000 }, 100, 40, [], line);
  return lines.map((l) => l.join(" "));
}

test("an analog channel with fewer samples than the strip has columns is a line from each to the next, but not across what was lost", () => {
  // 26 px high from 7: 4 V at 7, 0 V at 33. A sample every 25 px.
  assert.deepEqual(lined(250, [4, 0, 2, 2]), ["-0.5,7 0,7 25,33 50,20 75,20"]);
  // The third is no number, and the last, on its own, is a px wide.
  assert.deepEqual(lined(250, [4, 0, NaN, 2]), ["-0.5,7 0,7 25,33", "74.5,20 75.5,20"]);
  // Two lost after the second.
  assert.deepEqual(lined(100, [4, 0, 2, 2], { breaks: [{ index: 2, tick: 400, lost: 2 }] }), ["-0.5,7 0,7 10,33", "39.5,20 40,20 50,20"]);
});

test("one with several samples a column stands in each from its least to its greatest", () => {
  // Two a column: 0 and 4 V in the first ten, then 2 V.
  const lines = lined(5, Array.from({ length: 200 }, (_, i) => (i < 20 ? 4 * (i % 2) : 2)));
  assert.equal(lines.length, 100);
  assert.deepEqual([lines[0], lines[9], lines[50]], ["0.5,33.5 0.5,6.5", "9.5,33.5 9.5,6.5", "50.5,20.5 50.5,19.5"]);
});

const palette = { ink: "ink", rule: "rule", faultFill: "fault" } as unknown as Palette;
const NONE: Marks = { errors: [], searched: null, listed: null, laid: null, picked: null, cursors: { a: null, b: null }, pins: [] };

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

test("each cursor is a dashed line down the strip", () => {
  const { rects } = marked({ cursors: { a: 500, b: null } });
  assert.deepEqual(rects.map((r) => [r.x, r.y, r.w, r.h]), [0, 5, 10, 15, 20, 25, 30, 35].map((y) => [49.5, y, 1, 3]));
});

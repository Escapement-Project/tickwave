// A zoomed-out track's band: each column where items start is filled at the opacity its rate of
// starts gives on the channels' scale, the same at every count of columns.

import { test } from "node:test";
import assert from "node:assert/strict";
import { drawTracks, LANE_PX, PALE, type DrawTracks, type TrackRow } from "../src/render/decoded.ts";
import type { DensityRow, LaneAnswer } from "../src/decode/protocol.ts";
import type { Palette } from "../src/palette.ts";

/** Each `fillRect` a draw made, with the fill and the opacity it was made at. */
interface Fill {
  readonly x: number;
  readonly y: number;
  readonly w: number;
  readonly h: number;
  readonly style: string;
  readonly alpha: number;
}

/** A 2D context that keeps its fills, its state saved and restored as a canvas's is. */
function recorder(): { ctx: CanvasRenderingContext2D; fills: Fill[] } {
  const fills: Fill[] = [];
  const state = { fillStyle: "", strokeStyle: "", globalAlpha: 1, font: "", textAlign: "left", lineWidth: 1 };
  const saved: (typeof state)[] = [];
  const ctx = new Proxy(state, {
    get(target, key) {
      if (key in target) return target[key as keyof typeof state];
      if (key === "save") return () => saved.push({ ...target });
      if (key === "restore") return () => Object.assign(target, saved.pop());
      if (key === "fillRect") {
        return (x: number, y: number, w: number, h: number) => fills.push({ x, y, w, h, style: target.fillStyle, alpha: target.globalAlpha });
      }
      return () => {};
    },
    set(target, key, value) {
      (target as Record<string, unknown>)[key as string] = value;
      return true;
    },
  }) as unknown as CanvasRenderingContext2D;
  return { ctx, fills };
}

const palette = { ink: "#111", ink2: "#555", hair: "#999", rule: "#ccc", page: "#fff", wash: "#eee", attention: "#a00", trace: "#111", night: false } as unknown as Palette;

/** One track of one lane drawn zoomed out, its columns `per` ticks wide from tick 0 holding
 * `counts`, on a 1 GHz axis; the band's fills, by column. */
function bands(counts: number[], per: number, provisional = false): Fill[] {
  return drawn([{ lane: 0, lanes: 1, counts, marked: counts.map(() => 0) }], 1, false, per, provisional);
}

/** A track of `lanes` lanes, and a parts row under them where `parts`, drawn zoomed out from
 * `rows`, its columns `per` ticks wide from tick 0, on a 1 GHz axis; the bands' fills. */
function drawn(rows: DensityRow[], lanes: number, parts: boolean, per: number, provisional = false): Fill[] {
  const { ctx, fills } = recorder();
  const count = rows[0].counts.length;
  const row: TrackRow = { spec: { label: "SWD", lanes, parts, rows: [], roles: [] }, top: 0, height: (lanes + Number(parts)) * LANE_PX };
  const lane: LaneAnswer = {
    analysis: 0,
    settled: null,
    lost: [],
    provisional,
    deriving: false,
    skipped: false,
    density: { rows },
  };
  const d: DrawTracks = {
    ctx,
    palette,
    rows: [row],
    answers: [{ lane, columns: { x0: 0, per, count } }],
    plotLeft: 0,
    plotRight: count,
    view: { start: 0, end: count * per },
    timebase: { num: 1_000_000_000, den: 1 },
    xAt: (t) => t / per,
    measure: () => 0,
    font: () => "",
    labelPx: 12,
    roleColour: () => null,
    hover: null,
    selected: null,
  };
  drawTracks(d);
  return fills.filter((f) => f.style === palette.ink);
}

test("a zoomed-out column's band takes the opacity its rate of starts gives", () => {
  // Columns of a millisecond: 1, 10 and 100,000 starts are 1e3, 1e4 and 1e8 a second, which the
  // channels' scale (0.2 at 1 a second, 0.6 from 1e8, linear in the logarithm) puts at 0.35, 0.4
  // and 0.6. A column with none draws nothing.
  const fills = bands([1, 0, 10, 100_000], 1_000_000);
  assert.deepEqual(
    fills.map((f) => [f.x, Number(f.alpha.toFixed(6))]),
    [
      [0, 0.35],
      [2, 0.4],
      [3, 0.6],
    ],
  );
  for (const f of fills) assert.deepEqual([f.y, f.h], [3, LANE_PX - 6], "the lane's height");
});

test("a zoomed-out column's rate is of its own width: the same starts over twice the width shade paler", () => {
  // Ten starts over a millisecond and over two: 1e4 and 5e3 a second.
  const [one] = bands([10], 1_000_000);
  const [two] = bands([10], 2_000_000);
  assert.equal(Number(one.alpha.toFixed(6)), 0.4);
  // 0.2 + 0.4 × log10(5e3) / 8.
  assert.equal(Number(two.alpha.toFixed(6)), 0.384949);
  assert.ok(two.alpha < one.alpha);
});

test("a provisional window's band is pale over the band's own opacity", () => {
  const [f] = bands([10], 1_000_000, true);
  assert.equal(Number(f.alpha.toFixed(6)), Number((PALE * 0.4).toFixed(6)));
});

test("a zoomed-out row of two lanes fills both lanes' height", () => {
  // A row of one lane, then one of two under it: its band from the second lane's top to the
  // third's bottom, less the room at each.
  const rows: DensityRow[] = [
    { lane: 0, lanes: 1, counts: [10], marked: [0] },
    { lane: 1, lanes: 2, counts: [10], marked: [0] },
  ];
  const fills = drawn(rows, 3, false, 1_000_000);
  assert.deepEqual(
    fills.map((f) => [f.y, f.h]),
    [
      [3, LANE_PX - 6],
      [LANE_PX + 3, 2 * LANE_PX - 6],
    ],
  );
});

test("a zoomed-out parts row's band takes the opacity of every row's starts in its column together", () => {
  // 90 starts in one row and 10 in the other over a millisecond: the parts row's column counts
  // 100, 1e5 a second, which the scale puts at 0.2 + 0.4 × 5 / 8 = 0.45; the rows' at 0.448 and
  // 0.4.
  const rows: DensityRow[] = [
    { lane: 0, lanes: 1, counts: [90], marked: [0] },
    { lane: 1, lanes: 1, counts: [10], marked: [0] },
  ];
  const fills = drawn(rows, 2, true, 1_000_000);
  const parts = fills.filter((f) => f.y === 2 * LANE_PX + 3);
  assert.deepEqual(
    parts.map((f) => [f.h, Number(f.alpha.toFixed(6))]),
    [[LANE_PX - 6, 0.45]],
  );
});

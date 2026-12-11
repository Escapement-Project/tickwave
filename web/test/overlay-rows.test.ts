// Overlaid rows as the plot lays them out and draws them (ANNOTATIONS.md, "Overlays"): one row an
// overlay, at the earliest of its channels shown; a shared scale's one range over every trace and
// each its own's ranges, marked at their edges; the names column's label, key and marks; a row as
// tall as its names column needs; and each trace's colour and dash by its place in the overlay's
// list, whichever traces the row shows. Expected values are worked by hand.

import { test } from "node:test";
import assert from "node:assert/strict";
import { MemorySource } from "../src/memory-source.ts";
import { dashClip, Plot } from "../src/render/plot.ts";
import { formatMarks } from "../src/readouts.ts";
import type { Overlay } from "../src/render/overlay.ts";
import type { Palette } from "../src/palette.ts";
import { browser, context, frames, type Drawn } from "./plot-stub.ts";

const TRACE = "#111111";
const INK2 = "#222222";
const VERGE = "#ff0000";

const palette: Palette = {
  ink: "#000000",
  hair: "#000000",
  rule: "#000000",
  page: "#ffffff",
  wash: "#333333",
  attention: "#000000",
  trace: TRACE,
  ink2: INK2,
  night: false,
  fontText: "sans-serif",
  fontFigures: "monospace",
  lineWeight: 1.5,
  roleTokens: () => ({ colour: null, weight: null, dash: null }),
  seriesColour: (name: string) => (name === "verge" ? VERGE : null),
  dashToken: () => null,
};

/** An analog channel in `unit` of samples every 10 ticks to tick 400, alternating between `a`
 * and `b`, the first at `first`. */
const analog = (name: string, unit: string, a: number, b: number, first = 0) => ({
  kind: "analog" as const,
  name,
  end: 400,
  unit,
  first,
  period: { num: 10, den: 1 },
  resolution: null,
  values: Float64Array.from({ length: (400 - first) / 10 }, (_, i) => (i % 2 === 0 ? a : b)),
});

/** V5, V3 and V1 in volts, I in amps and T in degrees: Rails overlays the three rails on one
 * scale, and the other overlays I, whose series is verge, and T, dashed 2 1, each on its own. V5
 * lost the 3 samples before its first, at tick 30, and V3 the 2 before its first, at 20. */
const source = () =>
  new MemorySource(
    {
      title: "rails",
      timebase: { num: 1e6, den: 1 },
      length: 400,
      channels: [analog("V5", "V", 4.9, 5.1, 30), analog("V3", "V", 3.2, 3.4, 20), analog("V1", "V", 1.7, 1.9), analog("I", "A", 0.01, 0.12), analog("T", "°C", 20, 30)],
    },
    { levels: [16, 256] },
  );

const trace = (channel: number, more: Partial<Overlay["traces"][number]> = {}) => ({ channel, series: null, colour: null, dash: null, ...more });
const OVERLAYS: Overlay[] = [
  { label: "Rails", scale: "shared", traces: [trace(0), trace(1), trace(2)] },
  { label: null, scale: "own", traces: [trace(3, { series: "verge" }), trace(4, { dash: [2, 1] })] },
];

/** A plot showing `shown`, laid out 800 px wide and drawn once every row's base is in. */
async function drawn(t: { after: (f: () => void) => void }, shown: number[], set?: (p: Plot) => void, overlays = OVERLAYS, s = source()): Promise<{ plot: Plot; d: Drawn }> {
  const { frame } = browser(t);
  const d: Drawn = { texts: [], strokes: [], rects: [], clips: [] };
  const plot = new Plot({ getContext: () => context(d), style: {}, width: 0, height: 0 } as unknown as HTMLCanvasElement, {
    axis: false,
    lanes: 0,
    rowHeight: 26,
    analogHeight: 56,
    noteRules: false,
    labelPx: 11,
  });
  plot.palette = palette;
  // The samples V5 and V3 lost before their first, as a recording's header says.
  const read = await s.info();
  const info = { ...read, channels: read.channels.map((c, i) => (c.kind === "analog" && i < 2 ? { ...c, lostBefore: 3 - i } : c)) };
  plot.setRecording(s, info, shown);
  plot.overlays = overlays;
  set?.(plot);
  plot.view = { start: 0, end: info.length };
  plot.onRange = () => plot.resize(800, null);
  plot.resize(800, null);
  await frames(frame, 40);
  d.texts.length = 0;
  d.strokes.length = 0;
  d.rects!.length = 0;
  d.clips!.length = 0;
  plot.drawNow();
  return { plot, d };
}

test("an overlay takes one row, at the earliest of its channels the view shows, its traces in the overlay's order", async (t) => {
  const { plot } = await drawn(t, [4, 0, 1, 2, 3]);
  const rows = plot.layout!.rows;
  // T comes first, so the second overlay's row does; then Rails, at V5's place.
  assert.deepEqual(
    rows.map((r) => [r.overlay?.index, r.overlay?.traces.map((x) => [x.track.index, x.place])]),
    [
      [1, [[3, 0], [4, 1]]],
      [0, [[0, 0], [1, 1], [2, 2]]],
    ],
  );
  // A row's track is its first trace's, I's, though T leads the view.
  assert.equal(rows[0].track.index, 3);
  // Every channel still reads: the plot keeps a track for each.
  assert.deepEqual(plot.tracks.map((x) => x.index), [4, 0, 1, 2, 3]);
});

test("a shared scale gives every trace one range over all their values; each its own scale's traces have theirs, marked at their edges, a place finer once zoomed", async (t) => {
  const { plot, d } = await drawn(t, [0, 1, 2, 3, 4], (p) => p.ranges.set(4, { lo: 21.3, hi: 28.7 }));
  const [rails, own] = plot.layout!.rows;
  // 1.7 V to 5.1 V, out to round steps of 1 V (3.4 / 4 is 0.85, a step of 1).
  for (const x of rails.overlay!.traces) assert.deepEqual(x.range, { lo: 1, hi: 6, marks: { top: 6, bottom: 1, place: 0 } });
  // I, 0.01 to 0.12 A, in steps of 0.05 (0.11 / 4 is 0.0275); T zoomed to 21.3 to 28.7, whose
  // marks would step by 1, so its edges show to a tenth.
  const [i, temp] = own.overlay!.traces;
  assert.ok(Math.abs(i.range!.lo) < 1e-12 && Math.abs(i.range!.hi - 0.15) < 1e-12, JSON.stringify(i.range));
  assert.equal(i.range!.marks.place, -2);
  assert.deepEqual(temp.range, { lo: 21.3, hi: 28.7, marks: { top: 28.7, bottom: 21.3, place: -1 } });
  // The names column: Rails' marks, label and key; the other's stacked marks, I's then T's, its
  // label the channels' names, and its key.
  assert.deepEqual(d.texts, [
    ...formatMarks(6, 1, 0, "V"),
    "Rails",
    "V5",
    "V3",
    "V1",
    ...formatMarks(i.range!.marks.top, i.range!.marks.bottom, -2, "A"),
    ...formatMarks(28.7, 21.3, -1, "°C"),
    "I / T",
    "I",
    "T",
  ]);
});

test("an overlaid row is as tall as its names column needs, and no shorter than an analog row", async (t) => {
  const { plot } = await drawn(t, [0, 1, 2, 3, 4]);
  const [rails, own] = plot.layout!.rows;
  // Rails: a label and three key lines of 14 px, 56, and 12 more; two marks fit inside them.
  assert.equal(rails.height, 68);
  // The other: four stacked marks of 13 px, 52, and 12 more, over its label and two key lines.
  assert.equal(own.height, 64);
  // Set shorter, a row keeps the height its names column needs.
  const { plot: short } = await drawn(t, [0, 1, 2, 3, 4], (p) => p.heights.set(0, 40));
  assert.equal(short.layout!.rows[0].height, 68);
});

/** The strokes a row's traces took, as trace lines are drawn: two device pixels wide at a
 * weight of 1.5 and a device pixel ratio of 1, where a key's swatch is 1.5 wide. */
const traces = (d: Drawn) => [...new Set(d.strokes.filter((s) => s.width === 2).map((s) => `${s.style} ${s.dash.join(" ")}`))];

test("each trace draws in its colour and dash by its place in the overlay's list: the series', else the first place's trace colour and the second ink after, solid first and the neutral dashes after", async (t) => {
  const { d } = await drawn(t, [0, 1, 2, 3, 4]);
  // 6 2 6 6 and 6 2 2 2 2 2 at a 2 px line, the neutral dashes' fallbacks, at the trace's 2 px.
  assert.deepEqual(traces(d).sort(), [`${TRACE} `, `${INK2} 6 2 6 6`, `${INK2} 6 2 2 2 2 2`, `${VERGE} `, `${INK2} 4 2`].sort());
  // The keys' swatches, at the 1.5 px weight, in the same looks.
  const swatches = [...new Set(d.strokes.filter((s) => s.width === 1.5).map((s) => `${s.style} ${s.dash.join(" ")}`))];
  assert.deepEqual(swatches.sort(), [`${TRACE} `, `${INK2} 4.5 1.5 4.5 4.5`, `${INK2} 4.5 1.5 1.5 1.5 1.5 1.5`, `${VERGE} `, `${INK2} 3 1.5`].sort());
});

test("a row showing the second and third of an overlay's channels draws both in the second ink, with the second and third places' dashes", async (t) => {
  const { plot, d } = await drawn(t, [1, 2]);
  assert.deepEqual(plot.layout!.rows.map((r) => r.overlay?.traces.map((x) => x.place)), [[1, 2]]);
  assert.deepEqual(traces(d).sort(), [`${INK2} 6 2 6 6`, `${INK2} 6 2 2 2 2 2`].sort());
});

test("an overlaid row shades where any of its traces lost data once, the losses that meet as one", async (t) => {
  const { plot, d } = await drawn(t, [0, 1, 2, 3, 4]);
  const rails = plot.layout!.rows[0];
  // V5's loss, ticks 0 to 30, holds V3's, 0 to 20: one shade from the plot's left to tick 30.
  const shades = d.rects!.filter((r) => r.style === "#333333" && r.y === rails.top);
  assert.deepEqual(
    shades.map((r) => [r.x, r.x + r.w, r.h]),
    [[plot.layout!.plotLeft, plot.xAt(30), rails.height]],
  );
});

test("a key's swatch shows a whole period of its trace's dash, however long: the names column widens with it", async (t) => {
  // T dashed 20 20, a period of 40 line widths, 60 px at a 1.5 px line, against 2 1's 4.5, which
  // the swatch's least, 18 px, holds; a character is 7 px. The key: T's line, 60 + 4 + 7, now the
  // widest, over the label "I / T", 35: 36 more. The marks: T's, 60 + 4 + "30 °C" at 35, over
  // I's 18 + 4 + "150 mA" at 42: 35 more.
  const long: Overlay[] = [OVERLAYS[0], { ...OVERLAYS[1], traces: [OVERLAYS[1].traces[0], trace(4, { dash: [20, 20] })] }];
  const { plot: short } = await drawn(t, [0, 1, 2, 3, 4]);
  const { plot: wide } = await drawn(t, [0, 1, 2, 3, 4], undefined, long);
  assert.equal(wide.layout!.plotLeft - short.layout!.plotLeft, 36 + 35);
});

test("a dashed trace drawn as its columns' bands takes its dash along the row: its fill clipped to the dashes", async (t) => {
  // 4,000 samples of each rail over 800 px of plot, five a column: bands, not a line.
  const dense = new MemorySource(
    {
      title: "dense",
      timebase: { num: 1e6, den: 1 },
      length: 40_000,
      channels: ["V5", "V3", "V1"].map((name, k) => ({ ...analog(name, "V", 5 - k, 5.1 - k), end: 40_000, values: Float64Array.from({ length: 4000 }, (_, i) => (i % 2 ? 5 - k : 5.1 - k)) })),
    },
    { levels: [16, 256] },
  );
  const { plot, d } = await drawn(t, [0, 1, 2], undefined, [OVERLAYS[0]], dense);
  assert.equal(d.strokes.filter((s) => s.width === 2).length, 0, "no trace was stroked");
  const l = plot.layout!;
  // V3's dash, 6 2 6 6 at its 2 px: a 6 px dash every 12 px, from the plot's left; V1's, 6 2 2 2
  // 2 2, dashes of 6, 2 and 2 px every 16 px. V5, solid, takes no clip.
  const dashed = d.clips!.filter((c) => c.length > 1);
  assert.equal(dashed.length, 2);
  const [v3, v1] = dashed;
  const left = Math.round(l.plotLeft);
  assert.deepEqual(v3.slice(0, 3), [{ x: left, w: 6 }, { x: left + 8, w: 6 }, { x: left + 20, w: 6 }]);
  assert.deepEqual(v1.slice(0, 4), [{ x: left, w: 6 }, { x: left + 8, w: 2 }, { x: left + 12, w: 2 }, { x: left + 16, w: 6 }]);
});

test("dashClip: a dashed band's clip is its dashes from the stretch's start, and every steep column whole", () => {
  // 6 2 6 6 px from 100: dashes 100-106, 108-114, 120-126, 128-134, cut at 140.
  assert.deepEqual(dashClip(100, 140, [6, 2, 6, 6], []), [[100, 106], [108, 114], [120, 126], [128, 134]]);
  // A steep column at 115, in the gap from 114 to 120, draws; one at 103, in a dash, joins it.
  assert.deepEqual(dashClip(100, 140, [6, 2, 6, 6], [[103, 104], [115, 116]]), [[100, 106], [108, 114], [115, 116], [120, 126], [128, 134]]);
  // Steep columns from 112 to 122 bridge the gap and join the dashes either side; ones that just
  // fill the gap, 114 to 120, meet both dashes and join them too.
  assert.deepEqual(dashClip(100, 140, [6, 2, 6, 6], [[112, 122]]), [[100, 106], [108, 126], [128, 134]]);
  assert.deepEqual(dashClip(100, 140, [6, 2, 6, 6], [[114, 120]]), [[100, 106], [108, 126], [128, 134]]);
  // A zero dash or gap takes no room; the last dash stops at the end.
  assert.deepEqual(dashClip(0, 9, [0, 2, 3, 1], []), [[2, 5], [8, 9]]);
});

test("a steep column of a dashed band draws though it falls in a gap of the dash: a spike never vanishes", async (t) => {
  // V3 at 3.3 V, flat but for one-sample spikes; 4,000 samples over about 700 device px, five or
  // six a column, so V3 draws as bands, dashed 6 2 6 6. The shared range is 3 V to 5 V over the
  // 44 px between the row's edges, 22 px a volt, and the line 2 px: a band is steep where its
  // values span more than 2 px. Spikes of 1 V, 22 px; of 0.14 V, 3.08 px, just steep; and of
  // 0.07 V, 1.54 px, not.
  const spikes = Array.from({ length: 41 }, (_, k) => 50 + 97 * k);
  const small = Array.from({ length: 41 }, (_, k) => 20 + 97 * k);
  const tiny = Array.from({ length: 41 }, (_, k) => 80 + 97 * k);
  const v3 = Float64Array.from({ length: 4000 }, (_, i) => (spikes.includes(i) ? 4.3 : small.includes(i) ? 3.44 : tiny.includes(i) ? 3.37 : 3.3));
  const dense = new MemorySource(
    {
      title: "spikes",
      timebase: { num: 1e6, den: 1 },
      length: 40_000,
      channels: [
        { ...analog("V5", "V", 5, 5), end: 40_000, values: new Float64Array(4000).fill(5) },
        { ...analog("V3", "V", 3.3, 3.3), end: 40_000, values: v3 },
      ],
    },
    { levels: [16, 256] },
  );
  const overlay: Overlay = { label: "Rails", scale: "shared", traces: [trace(0), trace(1)] };
  const { plot, d } = await drawn(t, [0, 1], undefined, [overlay], dense);
  const l = plot.layout!;
  const left = Math.round(l.plotLeft);
  const per = 40_000 / Math.round(l.plotRight - l.plotLeft);
  const clip = d.clips!.find((c) => c.length > 1)!;
  const covered = (x: number) => clip.some((r) => r.x <= x && x < r.x + r.w);
  // Each steep spike's column is in the clip, and some of them fall in a gap of the dash, where
  // only the steep column's own rect draws them. A tiny spike in a gap is clipped as the flat
  // band around it is.
  const column = (i: number) => left + Math.floor((i * 10) / per);
  const inGap = (x: number) => [6, 7, 14, 15, 16, 17, 18, 19].includes((x - left) % 20);
  for (const [name, at] of [["1 V", spikes], ["0.14 V", small]] as const) {
    const columns = at.map(column);
    assert.deepEqual(columns.filter((x) => !covered(x)), [], name);
    assert.ok(columns.filter(inGap).length > 5, `${name}: ${columns.filter(inGap).length} in gaps`);
  }
  const tinyInGaps = tiny.map(column).filter(inGap);
  assert.ok(tinyInGaps.length > 5, `${tinyInGaps.length} tiny spikes in gaps`);
  assert.deepEqual(tinyInGaps.filter(covered), []);
});

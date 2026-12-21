// An overlaid row's scale, height and reading (ANNOTATIONS.md, "Overlays"): its traces as its
// scale moves them, under a shared scale one range and one set of limits; ranges the reader sets,
// every channel's of a shared overlay, that another subset of its channels keeps; its fit; its
// height, the overlay's, and its least; and the probe's reading, a line and a mark a trace. On the
// plot's node stand-ins (overlay-fixture.ts). Expected values are worked by hand.

import { test } from "node:test";
import assert from "node:assert/strict";
import { formatValue } from "../src/readouts.ts";
import type { Probed } from "../src/prober.ts";
import { frames } from "./plot-stub.ts";
import { MemorySource } from "../src/memory-source.ts";
import type { Overlay } from "../src/render/overlay.ts";
import { analog, drawn, INK2, trace, TRACE, VERGE } from "./overlay-fixture.ts";

// The prober waits for a rest on the page's timers, and puts its marks beside the canvas.
const g = globalThis as { window?: unknown; document?: unknown };
g.window = globalThis;
g.document = { createElement: () => ({ style: {}, setAttribute: () => {}, after: () => {}, remove: () => {}, hidden: false }) };
const { Prober } = await import("../src/prober.ts");

const ALL = [0, 1, 2, 3, 4];

/** Numbers equal within a part in 10^9, compared field by field. */
const near = (a: Record<string, unknown>, b: Record<string, unknown>) => {
  for (const k of Object.keys(b)) {
    const [x, y] = [a[k], b[k]];
    if (typeof y === "number") assert.ok(Math.abs((x as number) - y) <= 1e-9 * Math.max(1, Math.abs(y)), `${k}: ${String(x)}, expected ${y}`);
    else near(x as Record<string, unknown>, y as Record<string, unknown>);
  }
};

test("a shared scale's traces move as one: one range, and limits over the row's whole range zooming as far as the finest trace", async (t) => {
  const { plot } = await drawn(t, ALL);
  const rails = plot.rowTraces(0)!;
  // The row's whole range, 1 V to 6 V, its limits a ten-thousandth of its 5 V wide in, four times out.
  assert.deepEqual(rails.map((x) => x.index), [0, 1, 2]);
  for (const x of rails) near(x as never, { range: { lo: 1, hi: 6 }, limits: { whole: { lo: 1, hi: 6 }, minSpan: 0.0005, maxSpan: 20 } });
  // Each its own: I's 0 to 0.15 A and T's 20 to 30 degrees.
  const [i, temp] = plot.rowTraces(1)!;
  near(i as never, { index: 3, range: { lo: 0, hi: 0.15 }, limits: { minSpan: 0.000015, maxSpan: 0.6 } });
  near(temp as never, { index: 4, range: { lo: 20, hi: 30 }, limits: { minSpan: 0.001, maxSpan: 40 } });
});

test("a shared scale zooms in as far as its finest trace allows, every trace alike; each its own as far as its own", async (t) => {
  // V5 to a tenth of a volt, V3 to a thousandth: four steps, 0.4 V and 0.004 V. Shared, over
  // 3 V to 5.5 V, the finer for both; each its own, V5's over its own 0.2 V whole, which caps it
  // at 0.2 V, and V3's 0.004 V.
  const res = (c: ReturnType<typeof analog>, r: number) => ({ ...c, resolution: r });
  const s = new MemorySource(
    {
      title: "resolved",
      timebase: { num: 1e6, den: 1 },
      length: 400,
      channels: [res(analog("V5", "V", 4.9, 5.1), 0.1), res(analog("V3", "V", 3.2, 3.4), 0.001)],
    },
    { levels: [16, 256] },
  );
  const shared: Overlay = { label: null, scale: "shared", traces: [trace(0), trace(1)] };
  const { plot } = await drawn(t, [0, 1], undefined, [shared], s);
  assert.deepEqual(plot.rowTraces(0)!.map((x) => x.limits.minSpan), [0.004, 0.004]);
  const own: Overlay = { ...shared, scale: "own" };
  const { plot: owns } = await drawn(t, [0, 1], undefined, [own], s);
  near({ m: owns.rowTraces(0)!.map((x) => x.limits.minSpan) } as never, { m: { 0: 0.2, 1: 0.004 } });
});

test("a whole range is never finer than the resolution: a flat channel's is one step of it, and a shared row's one step of its finest", async (t) => {
  // A and B hold 0.1 V throughout, A to the millivolt and B to ten.
  const res = (c: ReturnType<typeof analog>, r: number) => ({ ...c, resolution: r });
  const s = new MemorySource(
    { title: "flat", timebase: { num: 1e6, den: 1 }, length: 400, channels: [res(analog("A", "V", 0.1, 0.1, 30), 0.001), res(analog("B", "V", 0.1, 0.1, 20), 0.01)] },
    { levels: [16, 256] },
  );
  // Each in a row of its own: A 0.1 V to 0.101 V, marked in thousandths; B to 0.11 V, in hundredths.
  const { plot } = await drawn(t, [0, 1], undefined, [], s);
  const [a, b] = plot.tracks.map((x) => plot.wholeRange(x));
  near({ a, b } as never, { a: { lo: 0.1, hi: 0.101, place: -3 }, b: { lo: 0.1, hi: 0.11, place: -2 } });
  // Shared, one step of A's, the finer.
  const shared: Overlay = { label: null, scale: "shared", traces: [trace(0), trace(1)] };
  const { plot: one } = await drawn(t, [0, 1], undefined, [shared], s);
  near({ r: one.rowTraces(0)!.map((x) => x.range) } as never, { r: { 0: { lo: 0.1, hi: 0.101 }, 1: { lo: 0.1, hi: 0.101 } } });
});

test("a set range's marks never carry a digit the channel doesn't: one where its steps leave one inside, and an own scale's ends to the channel's digits", async (t) => {
  // A holds 0.1 V, to the millivolt; B the same, to ten. A's whole range is 100 mV to 101 mV.
  const res = (c: ReturnType<typeof analog>, r: number) => ({ ...c, resolution: r });
  const s = new MemorySource(
    { title: "flat", timebase: { num: 1e6, den: 1 }, length: 400, channels: [res(analog("A", "V", 0.1, 0.1, 30), 0.001), res(analog("B", "V", 0.1, 0.1, 20), 0.01)] },
    { levels: [16, 256] },
  );
  const { plot, d, frame } = await drawn(t, [0], undefined, [], s);
  // Set 1 mV wide off its steps: a tenth of it is finer than the resolution, so the step is 1 mV,
  // and 101 mV is the one value inside: one mark, drawn once.
  plot.setRowRanges(0, [{ lo: 0.1003, hi: 0.1013 }]);
  plot.resize(800, null);
  await frames(frame, 40);
  near({ m: plot.layout!.rows[0].range!.marks } as never, { m: { top: 0.101, bottom: 0.101, place: -3 } });
  d.texts.length = 0;
  plot.drawNow();
  assert.deepEqual(d.texts.filter((x) => x.endsWith("V")), ["101\u00a0mV"]);
  // Each on its own scale, A set the same: its ends, 100.3 mV and 101.3 mV, to the millivolt, its
  // channel's digits, not a place finer than its marks.
  const own: Overlay = { label: null, scale: "own", traces: [trace(0), trace(1)] };
  const { plot: owns } = await drawn(t, [0, 1], undefined, [own], s);
  owns.setRowRanges(0, [{ lo: 0.1003, hi: 0.1013 }, { lo: 0.1, hi: 0.11 }]);
  owns.resize(800, null);
  await frames(frame, 40);
  const [a] = owns.layout!.rows[0].overlay!.traces;
  near({ m: a.range!.marks } as never, { m: { top: 0.1013, bottom: 0.1003, place: -3 } });
  // Shared, B first, set the same: marked by the finest resolution, A's millivolt, so 101 mV
  // alone. By B's 10 mV no step value would fall inside.
  const shared: Overlay = { label: null, scale: "shared", traces: [trace(1), trace(0)] };
  const { plot: one } = await drawn(t, [0, 1], undefined, [shared], s);
  one.setRowRanges(0, [{ lo: 0.1003, hi: 0.1013 }, { lo: 0.1003, hi: 0.1013 }]);
  one.resize(800, null);
  await frames(frame, 40);
  for (const x of one.layout!.rows[0].overlay!.traces) near({ m: x.range!.marks } as never, { m: { top: 0.101, bottom: 0.101, place: -3 } });
});

test("a shared range the reader sets is every channel's of the overlay, so a view of other channels of it keeps it; each its own sets each", async (t) => {
  const { plot, frame, s } = await drawn(t, ALL);
  plot.setRowRanges(0, [{ lo: 2, hi: 4 }]);
  plot.setRowRanges(1, [{ lo: 0.02, hi: 0.1 }, { lo: 22, hi: 28 }]);
  // Each within its limits, held about its middle: 0.02 to 0.1 comes back within a part in 10^9.
  assert.deepEqual([...plot.ranges.keys()].sort(), [0, 1, 2, 3, 4]);
  near(Object.fromEntries(plot.ranges) as never, { 0: { lo: 2, hi: 4 }, 1: { lo: 2, hi: 4 }, 2: { lo: 2, hi: 4 }, 3: { lo: 0.02, hi: 0.1 }, 4: { lo: 22, hi: 28 } });
  // Showing V3 and V1 only, as an inset might: Rails keeps the range though V5 isn't shown.
  plot.setRecording(s, plot.info!, [1, 2]);
  plot.resize(800, null);
  await frames(frame, 40);
  assert.deepEqual(plot.rowTraces(0)!.map((x) => x.range), [{ lo: 2, hi: 4 }, { lo: 2, hi: 4 }]);
  // Set while V5 isn't shown, within the whole range V3 and V1 give, 1.5 V to 3.5 V, V5 takes it
  // too: shown again, it leads the row with that range.
  plot.setRowRanges(0, [{ lo: 2, hi: 3 }]);
  plot.setRecording(s, plot.info!, ALL);
  plot.resize(800, null);
  await frames(frame, 40);
  assert.deepEqual(plot.rowTraces(0)!.map((x) => x.range), [{ lo: 2, hi: 3 }, { lo: 2, hi: 3 }, { lo: 2, hi: 3 }]);
  // Null shows the whole range again: every channel's of the overlay, from a view of two of them.
  plot.setRecording(s, plot.info!, [1, 2]);
  plot.resize(800, null);
  await frames(frame, 40);
  plot.setRowRanges(0, null);
  assert.deepEqual([...plot.ranges.keys()].sort(), [3, 4]);
});

test("a fit is each trace's values drawn, under a shared scale one range over all of them", async (t) => {
  const { plot } = await drawn(t, ALL);
  // The rails drew 1.7 V to 5.1 V; I 0.01 to 0.12 A and T 20 to 30.
  near({ r: plot.fitRanges(0) } as never, { r: { 0: { lo: 1.7, hi: 5.1 }, 1: { lo: 1.7, hi: 5.1 }, 2: { lo: 1.7, hi: 5.1 } } });
  near({ r: plot.fitRanges(1) } as never, { r: { 0: { lo: 0.01, hi: 0.12 }, 1: { lo: 20, hi: 30 } } });
});

test("a fit over a window takes what the line draws there: the samples in it, ends included, and its value where it crosses either end", async (t) => {
  // R's sample i is i volts at tick 10 i: shown alone, the third channel, as the first two take
  // losses before their first samples.
  const ramp = { ...analog("R", "V", 0, 0), values: Float64Array.from({ length: 40 }, (_, i) => i) };
  const s = new MemorySource({ title: "ramp", timebase: { num: 1e6, den: 1 }, length: 400, channels: [analog("A", "V", 0, 1), analog("B", "V", 0, 1), ramp] }, { levels: [16, 256] });
  const { plot, frame } = await drawn(t, [2], undefined, [], s);
  const fit = async (start: number, end: number) => {
    plot.view = { start, end };
    plot.resize(800, null);
    await frames(frame, 40);
    return plot.shownRange(2);
  };
  // The line crosses 95 at 9.5 V; 13 V, at 130, is drawn at the window's end.
  assert.deepEqual(await fit(95, 130), { lo: 9.5, hi: 13 });
  // It crosses 125 at 12.5 V, and 13 V lies past the window.
  assert.deepEqual(await fit(95, 125), { lo: 9.5, hi: 12.5 });
});

test("an overlaid row's height is the overlay's, whichever of its channels a view shows, and no less than its names column needs", async (t) => {
  const { plot, frame, s } = await drawn(t, ALL, (p) => p.overlayHeights.set(0, 90));
  assert.equal(plot.layout!.rows[0].height, 90);
  // Least: Rails' three traces, 68; the other's two on their own scales, 64; a channel's row none.
  assert.deepEqual([plot.rowLeast(0), plot.rowLeast(1)], [68, 64]);
  plot.setRecording(s, plot.info!, [1, 2, 3]);
  plot.resize(800, null);
  await frames(frame, 40);
  // V3 and V1 are Rails' row, at 90; I a row of its own.
  assert.deepEqual(plot.layout!.rows.map((r) => [r.overlay?.index ?? null, r.height]), [
    [0, 90],
    [null, 56],
  ]);
  // Two traces on one scale need a label and two key lines, 42, and 12 more.
  assert.deepEqual([plot.rowLeast(0), plot.rowLeast(1)], [54, null]);
});

test("the reading of an overlaid row is a line a trace shown, in its order, each its name, look and value, and a mark on each", async (t) => {
  const { plot, s } = await drawn(t, ALL);
  const info = plot.info!;
  const shown: (Probed | null)[] = [];
  const probe = new Prober(plot, () => ({ source: s, info }), (r) => shown.push(r));
  const rails = plot.layout!.rows[0];
  // At tick 105: V5's sample 7, from 30, is 5.1; V3's 8, from 20, 3.2; V1's 10, from 0, 1.7.
  probe.pointer = { x: plot.xAt(105.2), y: rails.top + rails.height / 2 };
  probe.probe();
  const r = shown.at(-1);
  assert.ok(r?.kind === "text", JSON.stringify(r));
  const v = (x: number) => formatValue(x, null, "V", undefined);
  assert.deepEqual(r.lines, [v(5.1), v(3.2), v(1.7)]);
  assert.deepEqual(r.traces, [
    { name: "V5", colour: TRACE, dash: null },
    { name: "V3", colour: INK2, dash: [3, 1, 3, 3] },
    { name: "V1", colour: INK2, dash: [3, 1, 1, 1, 1, 1] },
  ]);
  assert.deepEqual(r.points?.map((m) => [m.trace, m.lo, m.hi]), [
    [0, 5.1, 5.1],
    [1, 3.2, 3.2],
    [2, 1.7, 1.7],
  ]);
  assert.equal(plot.pointMarks.length, 3);
  // The own row: I, of series verge, and T, each its own.
  const own = plot.layout!.rows[1];
  probe.pointer = { x: plot.xAt(105.2), y: own.top + own.height / 2 };
  probe.probe();
  const o = shown.at(-1);
  assert.ok(o?.kind === "text");
  assert.deepEqual(o.traces?.map((x) => [x.name, x.colour]), [
    ["I", VERGE],
    ["T", INK2],
  ]);
  assert.equal(o.lines.length, 2);
});

test("a reading of some of an overlay's traces gives each its look by its place in the list", async (t) => {
  const { plot, s } = await drawn(t, [1, 2]);
  const shown: (Probed | null)[] = [];
  const probe = new Prober(plot, () => ({ source: s, info: plot.info! }), (r) => shown.push(r));
  const rails = plot.layout!.rows[0];
  probe.pointer = { x: plot.xAt(105.2), y: rails.top + rails.height / 2 };
  probe.probe();
  const r = shown.at(-1);
  assert.ok(r?.kind === "text");
  // V3 and V1, the second and third in the list: the second ink, and their places' dashes.
  assert.deepEqual(r.traces, [
    { name: "V3", colour: INK2, dash: [3, 1, 3, 3] },
    { name: "V1", colour: INK2, dash: [3, 1, 1, 1, 1, 1] },
  ]);
});

// The prober's reading where its view can't show the case on the fixtures: a measurement that fails,
// and a pulse measured to a gap of lost edges with the pointer past the gap and back. A plot of one
// digital row, a tick a pixel, over a source whose edges the test lists; the row's tile holds the
// edges of a narrow window, so a pulse past it is measured.

import { test, type TestContext } from "node:test";
import assert from "node:assert/strict";
import type { Probed } from "../src/prober.ts";
import type { Tile } from "../src/render/track.ts";
import type { AnalogChannel, Channel, DigitalChannel, Edges, RecordingInfo, Source } from "../src/source.ts";
import { of } from "../src/tr.ts";

// The prober waits for a rest on the page's timers.
(globalThis as { window?: unknown }).window = globalThis;
const { Prober, readAt } = await import("../src/prober.ts");

/** D: low to 1,000, high to 3,000, low to a gap from 4,000 to 5,000, low after it to 7,000, high
 * to the end, 10,000. */
const EDGES = [1000, 3000, 7000];
const channel: DigitalChannel = { kind: "digital", name: "D", end: 10_000, gaps: [{ from: 4000, to: 5000, level: 0 }] };
const info = { timebase: { num: 1_000_000_000, den: 1 }, length: 10_000, channels: [channel] } as unknown as RecordingInfo;

/** A source of D whose reads fail while `failing` says so. */
function source(failing: { now: boolean }): Source {
  const edges = async (_c: number, start: number, end: number): Promise<Edges> => {
    if (failing.now) throw new Error("unreadable");
    const ticks = EDGES.filter((t) => t >= start && t < end);
    return { level: (EDGES.filter((t) => t < start).length % 2) as 0 | 1, ticks: Float64Array.from(ticks) };
  };
  return { info: async () => info, edges, overview: async () => null, samples: async () => { throw new Error("digital"); } } as unknown as Source;
}

/** A plot of D's row, 0 to 10,000, a tick a pixel, its tile the edges of `window`. */
function plot(window: [number, number], src: Source) {
  const [start, end] = window;
  let tile: Tile | null = null;
  void src.edges(0, start, end).then((data) => (tile = { kind: "edges", start, end, data }));
  const track = { channel, index: 0, failed: false, get tile() { return tile; }, layers: () => (tile ? [{ tile, start, end }] : []) };
  // The row reads the plot's track, which a test swaps for another's.
  const p = {
    layout: { plotLeft: 0, plotRight: 10_000, rows: [{ top: 0, height: 20, get track() { return p.tracks[0]; } }] },
    view: { start: 0, end: 10_000 },
    tracks: [track],
    trackOf: () => p.tracks[0],
    pulseMark: null,
    hit: () => ({ area: "row", row: 0 }),
    tickAt: (x: number) => x,
    pixelAt: (x: number) => [Math.floor(x), Math.floor(x) + 1],
    markFits: () => ({ width: false, period: false }),
    mark: () => {},
  };
  return p;
}

/** A prober over `p`, and the readings it has given, in order. */
function prober(p: ReturnType<typeof plot>, src: Source) {
  const shown: (Probed | null)[] = [];
  const probe = new Prober(p as never, () => ({ source: src, info }), (r) => shown.push(r));
  return { probe, shown };
}

/** A reading's lines as the view's label begins them, with plain spaces. */
const lines = (r: Probed | null | undefined): string[] =>
  (!r ? [] : r.kind === "text" ? r.lines.map(of) : [`${r.figures.level} ${r.figures.width}`, ...(r.lost.before ? ["edges lost before"] : []), ...(r.lost.after ? ["edges lost after"] : [])]).map((l) =>
    l.replace(/\u00a0/g, " "),
  );

/** Lets the source's reads land, and what they start: promises, on no clock. */
const flush = async () => {
  for (let i = 0; i < 20; i++) await new Promise((r) => setImmediate(r));
};

/** The pointer's 150 ms rest on the test's mocked clock, and the measurement it starts landing. */
const rest = async (t: TestContext) => {
  t.mock.timers.tick(150);
  await flush();
};

test("a measurement that fails reads the level alone, and isn't asked again until the pointer leaves the pulse", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const failing = { now: false };
  const src = source(failing);
  // 2,000 to 2,010 of the high from 1,000 to 3,000: its edges past the tile.
  const p = plot([2000, 2010], src);
  await flush();
  const { probe, shown } = prober(p, src);
  failing.now = true;
  probe.pointer = { x: 2005, y: 10 };
  probe.probe();
  assert.deepEqual(lines(shown.at(-1)), ["high", "measuring…"]);
  await rest(t);
  assert.deepEqual(lines(shown.at(-1)), ["high"], "the level alone");
  // Still within the pulse: no measurement again, so the reads, readable now, change nothing.
  failing.now = false;
  probe.pointer = { x: 2008, y: 10 };
  probe.probe();
  await rest(t);
  assert.deepEqual(lines(shown.at(-1)), ["high"]);
  // Out of the row and back: measured.
  probe.pointer = null;
  probe.probe();
  probe.pointer = { x: 2005, y: 10 };
  probe.probe();
  await rest(t);
  assert.deepEqual(lines(shown.at(-1)), ["high 2.000 µs"]);
});

test("after a measurement fails, another pulse of the row is measured", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const failing = { now: false };
  const src = source(failing);
  // The high from 1,000 to 3,000 at 2,005: its measurement fails.
  const p = plot([2000, 2010], src);
  await flush();
  const { probe, shown } = prober(p, src);
  failing.now = true;
  probe.pointer = { x: 2005, y: 10 };
  probe.probe();
  await rest(t);
  assert.deepEqual(lines(shown.at(-1)), ["high"], "the level alone");
  // Straight on to the low from the start to 1,000, at 505, its reads readable now: measured.
  failing.now = false;
  const other = plot([500, 510], src);
  await flush();
  Object.assign(p, { tracks: other.tracks });
  probe.pointer = { x: 505, y: 10 };
  probe.probe();
  assert.deepEqual(lines(shown.at(-1)), ["low", "measuring…"], "not the failed pulse's level alone");
  await rest(t);
  assert.deepEqual(lines(shown.at(-1)), ["low at least 1.000 µs"]);
});

test("a pulse measured to a gap of lost edges doesn't read past the gap", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const src = source({ now: false });
  // 3,500 of the low from 3,000 to the gap at 4,000: measured, the gap bounding it after.
  const before = plot([3500, 3510], src);
  await flush();
  const { probe, shown } = prober(before, src);
  probe.pointer = { x: 3505, y: 10 };
  probe.probe();
  await rest(t);
  assert.deepEqual(lines(shown.at(-1)), ["low at least 1.000 µs", "edges lost after"]);
  // 6,000, in the low after the gap: another pulse, from the gap's end to 7,000, measured afresh.
  const after = plot([6000, 6010], src);
  await flush();
  Object.assign(before, { tracks: after.tracks });
  probe.pointer = { x: 6005, y: 10 };
  probe.probe();
  assert.deepEqual(lines(shown.at(-1)), ["low", "measuring…"], "not the pulse before the gap");
  await rest(t);
  assert.deepEqual(lines(shown.at(-1)), ["low at least 2.000 µs", "edges lost before"]);
  // Back at 3,505: the pulse before the gap, measured afresh, not the one past it.
  const back = plot([3500, 3510], src);
  await flush();
  Object.assign(before, { tracks: back.tracks });
  probe.pointer = { x: 3505, y: 10 };
  probe.probe();
  assert.deepEqual(lines(shown.at(-1)), ["low", "measuring…"], "not the pulse past the gap");
  await rest(t);
  assert.deepEqual(lines(shown.at(-1)), ["low at least 1.000 µs", "edges lost after"]);
});

/** What the label reads at each of `ticks`, a pixel `per` ticks wide, over the one row of `channel`
 * drawn from `tile`; null where it reads nothing. */
function readings(channel: Channel, tile: Tile, per: number, ticks: number[]): (Probed | null)[] {
  const track = { channel, index: 0, failed: false, tile, layers: () => [{ tile, start: tile.start, end: tile.end }] };
  const p = {
    layout: { plotLeft: 0, plotRight: 10_000 / per, rows: [{ top: 0, height: 20, track }] },
    view: { start: 0, end: 10_000 },
    pulseMark: null,
    hit: () => ({ area: "row", row: 0 }),
    tickAt: (x: number) => x * per,
    pixelAt: (x: number) => [Math.floor(x) * per, (Math.floor(x) + 1) * per],
    markFits: () => ({ width: false, period: false }),
    mark: () => {},
  };
  let shown: Probed | null = null;
  const probe = new Prober(p as never, () => ({ source: source({ now: true }), info }), (r) => (shown = r));
  return ticks.map((t) => {
    probe.pointer = { x: t / per, y: 10 };
    probe.probe();
    return shown;
  });
}

const said = (...a: Parameters<typeof readings>) => readings(...a).map((r) => r && lines(r));

test("a crowded pixel gives no time high where a bucket it reads meets a gap or the channel's end, and keeps its edges", () => {
  // Two edges a bucket of 100 ticks, high half its time, to the channel's end at 9,850.
  const lane: DigitalChannel = { kind: "digital", name: "D", end: 9850, gaps: [{ from: 4030, to: 4060, level: 0 }] };
  const data = { kind: "digital" as const, bucket: 100, start: 0, density: new Uint8Array(100).fill(5), duty: new Uint8Array(100).fill(7) };
  const tile: Tile = { kind: "digital-overview", start: 0, end: 10_000, asked: 200, data };
  const crowded = (high: string[]) => ["4 edges in 200 ns", ...high, "zoom in to measure"];
  const [whole, none] = [crowded(["high 46.4 to 53.6 %"]), crowded([])];
  assert.deepEqual(said(lane, tile, 200, [3900, 4010, 4080, 4199, 4200, 9700, 9820]), [whole, none, none, none, whole, whole, none]);
  // Of a source whose tick is 3/2 of the axis's, an edge can lie up to a tick later than the duty has
  // it: a fall and a rise a bucket, a tick of 100 either way.
  const merged: DigitalChannel = { ...lane, map: { origin: 0, offset: 0, m: { num: 3, den: 2 } } };
  assert.deepEqual(said(merged, tile, 200, [3900]), [crowded(["high 45.4 to 54.6 %"])]);
});

test("beside a name, a level changes at its edge's tick, not in the one before it", () => {
  // Rises at 1,000 and falls at 1,003, a pixel a tenth of a tick wide.
  const lane: DigitalChannel = { kind: "digital", name: "D", end: 10_000, gaps: [] };
  const tile: Tile = { kind: "edges", start: 900, end: 1100, data: { level: 0, ticks: Float64Array.from([1000, 1003]) } };
  const track = { channel: lane, tile, layers: () => [{ tile, start: 900, end: 1100 }] };
  const reads = (tick: number) => readAt(track, tick, [tick, tick + 0.1])?.[0];
  assert.deepEqual([999, 999.1, 999.9, 1000, 1000.5, 1002.9, 1003, 1003.5].map(reads), ["low", "low", "low", "high", "high", "high", "low", "low"]);
});

test("beside a gap that starts at a pixel's first whole tick, the pointer reads the pulse on its side", () => {
  // An edge every 3 ticks from 1,002, and a gap from 1,200 to 1,201. Pixel 110, of 10.905 ticks,
  // runs from 1,199.55 to 1,210.455: its whole ticks start with the gap's, and hold edges past it.
  const ticks = Float64Array.from({ length: 100 }, (_, i) => 1002 + 3 * i).filter((t) => t !== 1200 && t !== 1201);
  const lane: DigitalChannel = { kind: "digital", name: "D", end: 10_000, gaps: [{ from: 1200, to: 1201, level: 0 }] };
  const tile: Tile = { kind: "edges", start: 1000, end: 1400, data: { level: 0, ticks } };
  assert.deepEqual(said(lane, tile, 10.905, [1199.6, 1215]), [
    ["low at least 3 ns", "edges lost after"],
    ["4 edges in 11 ns", "high 45 %", "zoom in to measure"],
  ]);
});

test("an analog label says unmeasured over the samples lost before the first and after the last, past what a tile holds", () => {
  const c: AnalogChannel = { kind: "analog", name: "I", unit: "A", end: 9000, first: 1000, period: { num: 10, den: 1 }, count: 800, resolution: null, lostBefore: 20, lostAfter: 30 };
  const tile: Tile = { kind: "samples", start: 1000, end: 9000, data: { first: 0, values: new Float64Array(800).fill(0.5) } };
  assert.deepEqual(said(c, tile, 5, [500, 800, 995, 1000, 8995, 9000, 9295, 9300]), [null, ["unmeasured"], ["unmeasured"], ["500.0 mA"], ["500.0 mA"], ["unmeasured"], ["unmeasured"], null]);
});

test("an analog label has no value in a pause, however near its samples, and says unmeasured over lost ones", () => {
  // Samples every 10 ticks to 4,000, 100 of them lost, a pause to 7,005, then samples again.
  const c: AnalogChannel = { kind: "analog", name: "I", unit: "A", end: 10_005, first: 0, period: { num: 10, den: 1 }, count: 700, resolution: null, breaks: [{ index: 400, tick: 7005, lost: 100 }] };
  const samples: Tile = { kind: "samples", start: 0, end: 10_000, data: { first: 0, values: new Float64Array(700).fill(0.5) } };
  assert.deepEqual(said(c, samples, 5, [3995, 4000, 4500, 5000, 6000, 7000, 7005]), [["500.0 mA"], ["unmeasured"], ["unmeasured"], null, null, null, ["500.0 mA"]]);
  // The pixel from 7,003 holds samples from 7,005 on, all alike: marked at its middle, not on the
  // last sample before the pause.
  const [read] = readings(c, samples, 47, [7003]);
  assert.deepEqual([lines(read), read?.kind === "text" && read.points?.map((p) => p.tick)], [["500.0 mA"], [7026.5]]);
  // From buckets of 40 ticks, the one from 7,000 holds the pause's last ticks and samples after it:
  // the pixel from 6,956 to 7,003 meets it, and lies in the pause.
  const buckets = (empty: number) => Float64Array.from({ length: 250 }, (_, k) => (k >= 100 && k < 175 ? empty : 0.5));
  const data = { kind: "analog" as const, bucket: 40, start: 0, min: buckets(Infinity), max: buckets(-Infinity) };
  const overview: Tile = { kind: "analog-overview", start: 0, end: 10_000, asked: 40, data };
  assert.deepEqual(said(c, overview, 47, [3995, 4500, 6900, 7000, 7005]), [["500.0 mA"], ["unmeasured"], null, null, ["500.0 mA"]]);
});

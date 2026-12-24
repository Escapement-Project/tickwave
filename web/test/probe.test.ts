// The view's point measurements: a pulse around a tick, the edges past what is loaded, the figures
// with their digits, and an analog channel at a pixel. Expected values are worked by hand. The
// pure cases are in testdata/view/probe.json, which the Rust view core's tests read too, with the
// pulses below written out over the edges these tests read; the cases that read a MemorySource
// are here.

import { test } from "node:test";
import assert from "node:assert/strict";
import { MemorySource, type MemoryRecording } from "../src/memory-source.ts";
import {
  analogFromOverview,
  analogFromSamples,
  completePulse,
  denseFigures,
  denseFromEdges,
  denseFromOverview,
  findEdge,
  formatDuty,
  knownSpan,
  pulseFigures,
  pulseFromEdges,
  type Dense,
  type EdgeAt,
  type Known,
  type Pulse,
} from "../src/probe.ts";
import { dataEnd, inChannel, type AnalogChannel, type DigitalChannel, type Edges, type Source, type Tick } from "../src/source.ts";
import { ONE } from "../src/readouts.ts";
import { ratio, runTable, type Row } from "./tables.ts";

/** A tick alike on the axis and in its source is a number in the table, and else `[axis, source]`. */
type TickRow = number | [number, number];
const tick = (t: TickRow): Tick => (typeof t === "number" ? { axis: t, source: t } : { axis: t[0], source: t[1] });
const tickRow = (t: Tick): TickRow => (t.axis === t.source ? t.axis : [t.axis, t.source]);

/** An edge as the table writes it: undefined, where the edges in hand don't reach it, is "unread". */
const edgeRow = (e: EdgeAt) => (e === undefined ? "unread" : e && tickRow(e));
const edge = (e: TickRow | null | "unread"): EdgeAt => (e === "unread" ? undefined : e === null ? null : tick(e));
const pulse = (p: { level: 0 | 1; start: TickRow | null; end: TickRow | null; next: TickRow | null }): Pulse => ({ level: p.level, start: edge(p.start), end: edge(p.end), next: edge(p.next) });
const pulseRow = (p: Pulse) => ({ level: p.level, start: edgeRow(p.start), end: edgeRow(p.end), next: edgeRow(p.next) });
const known = (k: { start: TickRow; end: TickRow }): Known => ({ start: tick(k.start), end: tick(k.end) });

/** A row's channel: its `map`, and its edges in its source's ticks beside them where they are given. */
const channel = (a: Row["args"]): DigitalChannel => ({
  kind: "digital",
  name: "D",
  end: 0,
  ...(a.map && { map: { ...a.map, m: ratio(a.map.m) } }),
  ...(a.edges.source && { sourceTicks: [0, 0] as const }),
});
const edges = (e: { level: 0 | 1; ticks: number[]; source?: number[] }): Edges => ({ level: e.level, ticks: Float64Array.from(e.ticks), ...(e.source && { sourceTicks: Float64Array.from(e.source) }) });

/** A crowded pixel as the table writes it: an absent exact or share is null. */
const dense = (d: Dense) => ({ edges: [...d.edges], ticks: d.ticks, exact: d.exact ?? null, share: d.share ? [...d.share] : null });

runTable("probe", {
  pulse_from_edges: (a) => pulseRow(pulseFromEdges(edges(a.edges), channel(a), a.from, a.to, known(a.known), a.tick)),
  pulse_figures: (a) => {
    const f = pulseFigures(pulse(a.pulse), ratio(a.timebase), known(a.known), ratio(a.m ?? [1, 1]));
    return { level: f.level, width: f.width, inverse_width: f.inverseWidth, period: f.period, frequency: f.frequency, duty: f.duty };
  },
  format_duty: (a) => formatDuty(a.high, a.period),
  analog_from_samples: (a) => {
    const c: AnalogChannel = { kind: "analog", name: "V", end: a.end, unit: "V", first: a.runs.first, period: ratio(a.runs.period), count: a.runs.count, resolution: null, min: 0, max: 1, ...(a.runs.breaks && { breaks: a.runs.breaks }) };
    return analogFromSamples(c, { first: a.samples.first, values: Float64Array.from(a.samples.values) }, a.t0, a.t1, a.tick);
  },
  analog_from_overview: (a) => analogFromOverview({ kind: "analog", bucket: a.overview.bucket, start: a.overview.start, min: Float64Array.from(a.overview.min), max: Float64Array.from(a.overview.max) }, a.t0, a.t1),
  known_span: (a) => {
    const { start, end, gaps, map, source } = a.channel;
    const c: DigitalChannel = {
      kind: "digital",
      name: "D",
      start,
      end,
      gaps: gaps.map(([from, to]: [number, number], k: number) => ({ from, to, level: 0 as const, ...(source && { sourceTicks: source.gaps[k] }) })),
      ...(map && { map: { ...map, m: ratio(map.m) } }),
      ...(source && { sourceTicks: [source.start, source.end] as const }),
    };
    const k = knownSpan(c, a.tick ?? undefined);
    return { start: tickRow(k.start), end: tickRow(k.end) };
  },
  data_end: (a) => {
    const { first, phase, period, count, breaks, map } = a.runs;
    const runs = { first, period: ratio(period), count, ...(phase && { phase: ratio(phase) }), ...(breaks && { breaks }), ...(map && { map: { ...map, m: ratio(map.m) } }) };
    return dataEnd(runs, a.kept_to ?? undefined, a.length);
  },
  dense_from_edges: (a) => dense(denseFromEdges(edges(a.edges), channel(a), a.t0, a.t1, known(a.known))),
  dense_from_overview: (a) =>
    dense(denseFromOverview({ kind: "digital", bucket: a.overview.bucket, start: a.overview.start, density: Uint8Array.from(a.overview.density), duty: Uint8Array.from(a.overview.duty) }, a.t0, a.t1, known(a.known), a.length, ratio(a.m ?? [1, 1]))),
  dense_figures: (a) => denseFigures({ edges: a.dense.edges, ticks: a.dense.ticks, ...(a.dense.exact && { exact: a.dense.exact }), ...(a.dense.share && { share: a.dense.share }) }, ratio(a.timebase), ratio(a.step ?? [1, 1])),
});

const NS = { num: 1_000_000_000, den: 1 };

/** A channel whose source's ticks are the axis's, over the whole of `recording`. */
const D: DigitalChannel = { kind: "digital", name: "D", end: 60_000_000 };
const WHOLE = known({ start: 0, end: 60_000_000 });

/** A clock, then a long quiet stretch, then three edges: 10 ns high, 15 low, from tick 100. */
function recording(): MemoryRecording {
  const ticks: number[] = [];
  for (let t = 100; t < 100 + 25 * 40; t += 25) ticks.push(t, t + 10);
  ticks.push(50_000_000, 50_000_627, 50_001_274);
  return { title: "probe", timebase: NS, length: 60_000_000, channels: [{ kind: "digital", name: "CLK", end: 60_000_000, initial: 0, ticks: new Float64Array(ticks) }] };
}

/** A source that counts the edge ticks it hands out, to show a search reads little. */
function counting(source: Source): { source: Source; read: () => number } {
  let read = 0;
  return {
    source: new Proxy(source, {
      get(target, key) {
        const v = Reflect.get(target, key);
        if (key !== "edges" || typeof v !== "function") return typeof v === "function" ? v.bind(target) : v;
        return async (...args: Parameters<Source["edges"]>) => {
          const e = await target.edges(...args);
          read += e.ticks.length;
          return e;
        };
      },
    }),
    read: () => read,
  };
}

test("a pulse from the edges in hand: its level and edges, and what lies past them", async () => {
  const src = new MemorySource(recording());
  const e = await src.edges(0, 100, 300);
  // Tick 112 is in the low between the edges at 110 and 125; its period runs to the next fall, at 135.
  assert.deepEqual(pulseRow(pulseFromEdges(e, D, 100, 300, WHOLE, 112)), { level: 0, start: 110, end: 125, next: 135 });
  // An edge at the tick starts the pulse there.
  assert.deepEqual(pulseRow(pulseFromEdges(e, D, 100, 300, WHOLE, 125)), { level: 1, start: 125, end: 135, next: 150 });
  // Before the first edge, from the capture's start: no edge there to find.
  const head = await src.edges(0, 0, 105);
  assert.deepEqual(pulseRow(pulseFromEdges(head, D, 0, 105, WHOLE, 50)), { level: 0, start: null, end: 100, next: "unread" });
  // Edges past the span read are not known yet.
  const mid = await src.edges(0, 10_000_000, 10_000_100);
  // The clock's 80 edges leave the quiet stretch low.
  assert.deepEqual(pulseRow(pulseFromEdges(mid, D, 10_000_000, 10_000_100, WHOLE, 10_000_050)), { level: 0, start: "unread", end: "unread", next: "unread" });
});

test("a channel's data runs to one tick before its end, and no edge lies past a span that reaches it", async () => {
  const src = new MemorySource(recording());
  const clk = (await src.info()).channels[0];
  assert.equal(inChannel(clk, 59_999_999), true);
  assert.equal(inChannel(clk, 60_000_000), false);
  assert.equal(inChannel(clk, -1), false);
  // A span read up to the end holds every edge there is: the pulse runs to the end of what is known.
  const tail = await src.edges(0, 59_999_990, 60_000_000);
  assert.deepEqual(pulseRow(pulseFromEdges(tail, D, 59_999_990, 60_000_000, WHOLE, 59_999_995)), { level: 1, start: "unread", end: null, next: null });
  // One tick short of the end, an edge could still sit on the last tick.
  const short = await src.edges(0, 59_999_990, 59_999_999);
  assert.deepEqual(pulseRow(pulseFromEdges(short, D, 59_999_990, 59_999_999, WHOLE, 59_999_995)), { level: 1, start: "unread", end: "unread", next: "unread" });
});

test("the edges of a long quiet stretch are found through the overview, reading few edges", async () => {
  const { source, read } = counting(new MemorySource(recording()));
  assert.deepEqual(await findEdge(source, 0, D, 10_000_000, 60_000_001, 1, undefined), tick(50_000_000));
  assert.deepEqual(await findEdge(source, 0, D, 1, 10_000_001, -1, undefined), tick(1_085));
  assert.deepEqual(await findEdge(source, 0, D, 50_001_275, 60_000_001, 1, undefined), null);
  assert.ok(read() < 200, `read ${read()} edge ticks`);
  const p = await completePulse(source, 0, D, { level: 0, start: undefined, end: undefined, next: undefined }, 10_000_050, WHOLE);
  assert.deepEqual(pulseRow(p), { level: 0, start: 1_085, end: 50_000_000, next: 50_000_627 });
});

test("a pulse the source stamped with one time: the pulse before it ends there, and so does its period", async () => {
  // High from 10, a low pulse at 20 too short to time, high to 30; then quiet until a pair at 50,000,000.
  const ticks = new Float64Array([10, 20, 20, 30, 50_000_000, 50_000_000, 50_000_500]);
  const source = new MemorySource({ title: "pair", timebase: NS, length: 60_000_000, channels: [{ kind: "digital", name: "D", end: 60_000_000, initial: 0, ticks }] });
  const e = await source.edges(0, 0, 100);
  assert.deepEqual(pulseRow(pulseFromEdges(e, D, 0, 100, WHOLE, 19)), { level: 1, start: 10, end: 20, next: 20 });
  assert.deepEqual(pulseRow(pulseFromEdges(e, D, 0, 100, WHOLE, 20)), { level: 1, start: 20, end: 30, next: "unread" });
  // That pulse's duty is probe.json's.
  // Found by search: the period ends at the pair's second edge, not at the edge after it.
  const p = await completePulse(source, 0, D, { level: 0, start: undefined, end: undefined, next: undefined }, 10_000_000, WHOLE);
  assert.deepEqual(pulseRow(p), { level: 0, start: 30, end: 50_000_000, next: 50_000_000 });
});

const NB = "\u00a0";

test("a pixel too crowded for a pulse reads its edges and its time high, exactly, from edges", () => {
  // High at 0; edges at 10, 20, 25 and 40, two at 50. The pixel [12, 42): low from the edge at
  // 10 to 20, high to 25, low to 40, high to 42: 7 of its 30 ticks high, and three edges.
  const e = { level: 1 as const, ticks: Float64Array.from([10, 20, 25, 40, 50, 50]) };
  const d = denseFromEdges(e, D, 12, 42, known({ start: 0, end: 100 }));
  assert.deepEqual(d, { edges: [3, 3], ticks: 30, exact: { high: 7, known: 30 } });
  assert.deepEqual(denseFigures(d, NS), [`3 edges in 30${NB}ns`, `high 23${NB}%`]);
  // An edge at the pixel's first tick counts, and sets the level there; two at one tick count
  // twice and hold no time. [40, 52): high from 40, low and high again at 50: high throughout.
  assert.deepEqual(denseFromEdges(e, D, 40, 52, known({ start: 0, end: 100 })), { edges: [3, 3], ticks: 12, exact: { high: 12, known: 12 } });
  // Held to the channel's known span, high after the pair: past its end nothing is counted.
  assert.deepEqual(denseFromEdges(e, D, 90, 120, known({ start: 0, end: 100 })), { edges: [0, 0], ticks: 10, exact: { high: 10, known: 10 } });
});

test("from an overview, the bounds its buckets' densities and duties give, over the buckets the pixel meets, whole", () => {
  const o = (density: number[], duty: number[]) => ({ kind: "digital" as const, bucket: 100, start: 0, density: Uint8Array.from(density), duty: Uint8Array.from(duty) });
  const ov = o([0, 9, 5, 13, 1, 1, 0], [14, 10, 12, 7, 0, 14, 15]);
  // Bucket 1 alone: density 9 is four edges exactly; duty 10 is a share from 19/28 to 21/28.
  const one = denseFromOverview(ov, 150, 160, WHOLE, 10_000, ONE);
  assert.deepEqual(one, { edges: [4, 4], ticks: 100, share: [19 / 28, 21 / 28] });
  assert.deepEqual(denseFigures(one, NS), [`4 edges in 100${NB}ns`, `high 67.9 to 75.0${NB}%`]);
  // Buckets 1 and 2: four and two edges; the shares weighted by their ticks.
  const two = denseFromOverview(ov, 150, 250, WHOLE, 10_000, ONE);
  assert.deepEqual(two, { edges: [6, 6], ticks: 200, share: [(19 + 23) / 56, (21 + 25) / 56] });
  assert.deepEqual(denseFigures(two, NS), [`6 edges in 200${NB}ns`, `high 75.0 to 82.1${NB}%`]);
  // Density 13 stands for eight or nine edges.
  assert.deepEqual(denseFigures(denseFromOverview(ov, 300, 310, WHOLE, 10_000, ONE), NS)[0], `8 to 9 edges in 100${NB}ns`);
  // A bucket with an edge and duty 0 spent some time high, under 1/28 of it; duty 14, over 27/28.
  assert.deepEqual(denseFigures(denseFromOverview(ov, 400, 410, WHOLE, 10_000, ONE), NS), [`1 edge in 100${NB}ns`, `high under 3.6${NB}%`]);
  assert.deepEqual(denseFigures(denseFromOverview(ov, 500, 510, WHOLE, 10_000, ONE), NS), [`1 edge in 100${NB}ns`, `high over 96.4${NB}%`]);
  // A bucket that says it lies outside the kept span adds no time; the last is held to the length.
  assert.deepEqual(denseFromOverview(ov, 550, 650, known({ start: 0, end: 640 }), 640, ONE), { edges: [1, 1], ticks: 140, share: [27 / 28, 1] });
  // And weighs as what it holds of it: 100 ticks under 1/28 high, then 50 over 27/28.
  const cut = o([0, 1, 1], [14, 0, 14]);
  assert.deepEqual(denseFromOverview(cut, 150, 250, known({ start: 0, end: 250 }), 250, ONE), { edges: [2, 2], ticks: 150, share: [(100 * 0 + 50 * (27 / 28)) / 150, (100 * (1 / 28) + 50 * 1) / 150] });
  assert.deepEqual(denseFigures(denseFromOverview(o([0], [15]), 0, 10, known({ start: 0, end: 100 }), 100, ONE), NS), [`0 edges in 100${NB}ns`]);
});

test("where two of the source's ticks share one on the axis, a pulse is found by either, each edge its own tick", async () => {
  // Each of the source's ticks lasts 2/3 of the axis's, so 1 lies at 0 with the start, 2 at 1 with
  // none, 8 at 5, 9 at 6 and 10 there too, and 21 and 22 at 14. Low before the first, to 60, at 40.
  const own = [1, 2, 8, 9, 10, 21, 22, 40];
  const at = (k: number) => Math.floor((2 * k) / 3);
  const c: DigitalChannel = { kind: "digital", name: "D", end: 40, map: { origin: 0, offset: 0, m: { num: 2, den: 3 } }, sourceTicks: [0, 60] };
  const source = {
    edges: async (_c: number, start: number, end: number): Promise<Edges> => {
      const inside = own.filter((k) => at(k) >= start && at(k) < end);
      return { level: (own.filter((k) => at(k) < start).length & 1) as 0 | 1, ticks: Float64Array.from(inside, at), sourceTicks: Float64Array.from(inside) };
    },
  } as Source;
  const whole = knownSpan(c);
  assert.deepEqual(whole, { start: { axis: 0, source: 0 }, end: { axis: 40, source: 60 } });
  for (let t = 0; t < 40; t++) {
    const i = own.filter((k) => at(k) <= t).length;
    const edge = (k: number | undefined) => (k === undefined ? null : { axis: at(k), source: k });
    const want: Pulse = { level: (i & 1) as 0 | 1, start: edge(own[i - 1]), end: edge(own[i]), next: edge(own[i + 1]) };
    assert.deepEqual(pulseFromEdges(await source.edges(0, 0, 40), c, 0, 40, whole, t), want, `in hand at ${t}`);
    const near = pulseFromEdges(await source.edges(0, t, t + 1), c, t, t + 1, whole, t);
    assert.deepEqual(await completePulse(source, 0, c, near, t, whole), want, `searched from ${t}`);
    const unread = { level: want.level, start: undefined, end: undefined, next: undefined };
    assert.deepEqual(await completePulse(source, 0, c, unread, t, whole), want, `searched at ${t}`);
  }
});

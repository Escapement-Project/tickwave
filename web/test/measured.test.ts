// The list A to B's count of the gaps a span meets, for a channel whose gaps its info states and
// for one whose list is in pages (fixtures/paged-gaps.tickwave, written by
// crates/format/examples/gaps.rs), where the samples and the periods its figures go to are, and the
// period figures a selection's event carries. Expected values are worked by hand, the gaps' from
// the example's rules.

import { test } from "node:test";
import assert from "node:assert/strict";
import { between, periodPlace, samplePlace, selectedPeriods, valueAt, type Read, type Span } from "../src/elements/measured.ts";
import type { Cycles } from "../src/readouts.ts";
import { axisTick, channelSampleTick, mapOf, sampleHolding, spanned, type AnalogChannel, type DigitalChannel, type RecordingInfo, type Source } from "../src/source.ts";
import { openTickwave } from "../scripts/node-wasm.ts";

const gapsIn = async (l: Read, index: number, start: number, end: number) => (await between(l, index, { start, end }, "rise"))!.gaps;

// paged-gaps' A rises at 4 j µs for j from 1 to 249 and falls 2 µs later, and is not known from
// 0.5 to 1.5 µs into each odd cycle j up to 199: 100 gaps, 4,500 to 5,500 ticks, 12,500 to 13,500,
// and on to 796,500 to 797,500. B is known throughout.
const SPANS: [number, number, number][] = [
  [0, 1_000_000, 100],
  // Cycles 3 to 11's.
  [10_000, 50_000, 5],
  // Inside one.
  [12_600, 13_000, 1],
  // From one's end: it shares no tick with the span.
  [13_500, 16_000, 0],
  // To one's start: nor does the next.
  [16_000, 20_500, 0],
  [16_000, 20_501, 1],
];

test("a channel whose gaps are in pages counts those an overview over the span carries", async () => {
  const r = await openTickwave("fixtures/paged-gaps.tickwave");
  const a = r.info.channels[0];
  assert.ok(a.kind === "digital" && a.paged && a.gaps === undefined, "A's gaps are in pages");
  const l = { info: r.info, source: r as unknown as Source };
  for (const [from, to, n] of SPANS) assert.equal(await gapsIn(l, 0, from, to), n, `[${from}, ${to})`);
  assert.equal(await gapsIn(l, 1, 0, 1_000_000), 0);
});

test("where the source gives no overview, the span's edges carry the gaps", async () => {
  const r = await openTickwave("fixtures/paged-gaps.tickwave");
  let overviews = 0;
  const source: Source = {
    info: async () => r.info,
    edges: (c, s, e, signal) => r.edges(c, s, e, signal),
    overview: async () => {
      overviews++;
      return null;
    },
    samples: (c, s, e, signal) => r.samples(c, s, e, signal),
    prefetch: async () => {},
  };
  for (const [from, to, n] of SPANS) assert.equal(await gapsIn({ info: r.info, source }, 0, from, to), n, `[${from}, ${to})`);
  assert.equal(overviews, SPANS.length);
});

test("a cursor on a tick two samples share reads the last of them, and none where samples were lost", async () => {
  // Sample i holds i, a sample a tick of a source shortened by a tenth: samples 0 and 1 lie at 0
  // and 0.9, both on tick 0, and so two do every ninth tick. The run from sample 40 starts at the
  // source's tick 60, after 5 lost and a pause.
  const map = { origin: 0, offset: 0, m: { num: 9, den: 10 } };
  const c: AnalogChannel = { kind: "analog", name: "A", unit: "V", end: 90, first: 0, period: { num: 1, den: 1 }, count: 80, resolution: null, map, breaks: [{ index: 40, tick: 60, lost: 5 }] };
  const place = (i: number) => axisTick(mapOf(c), i < 40 ? i : i + 20);
  const source = {
    samples: async (_c: number, start: number, end: number) => {
      const held = Array.from({ length: c.count }, (_, i) => i).filter((i) => place(i) >= start && place(i) < end);
      return { first: held[0] ?? 0, values: Float64Array.from(held) };
    },
  } as unknown as Source;
  const l = { info: { channels: [c] } as unknown as RecordingInfo, source };
  let shared = 0;
  for (let tick = 0; tick < 90; tick++) {
    const held = Array.from({ length: c.count }, (_, i) => i).filter((i) => place(i) === tick);
    // The run of 40 ends at 36, and the next starts at 54.
    const want = held.at(-1) ?? null;
    assert.equal(await valueAt(l, 0, tick), want, `${tick}`);
    assert.equal(want === null, tick >= 36 && tick < 54, `${tick}`);
    shared += Number(held.length > 1);
  }
  assert.ok(shared > 5, `${shared}`);
});

test("a selection's event gives its periods in the recording's ticks, whole or not", () => {
  const stats = { count: 3, sourceMedian: 1000, sourceMin: 998, sourceMax: 1001, used: 3, runs: 1, sourceSpan: 2999 };
  // 24 MHz on a 1 GHz axis, 125/3 ticks to each of the source's.
  assert.deepEqual(selectedPeriods(stats, { num: 125, den: 3 }), { count: 3, median: 125_000 / 3, min: 124_750 / 3, max: 125_125 / 3, used: 3, runs: 1, span: 374_875 / 3 });
  assert.deepEqual(selectedPeriods({ ...stats, sourceMedian: null }, { num: 1, den: 1 }), { count: 3, median: null, min: 998, max: 1001, used: 3, runs: 1, span: 2999 });
});

/** The first tick of a sample that reads `value` in [start, end), found by reading every one. */
async function scanned(l: { info: RecordingInfo; source: Source }, index: number, span: Span, value: number): Promise<number | null> {
  const c = l.info.channels[index] as AnalogChannel;
  const s = await l.source.samples(index, 0, l.info.length);
  const cc = spanned(c, s.listed) as AnalogChannel;
  // The sample held as the span starts counts too, though its tick lies before.
  const ticks = Array.from(s.values, (_, k) => channelSampleTick(cc, s.first + k));
  const held = ticks.findLastIndex((t) => t <= span.start);
  const k = s.values.findIndex((v, k) => v === value && ticks[k] < span.end && (ticks[k] >= span.start || (k === held && sampleHolding(cc, span.start) !== null)));
  return k < 0 ? null : ticks[k];
}

test("the least and the greatest of a span go to the first sample that reads them, the one its start lies in among them", async () => {
  const r = await openTickwave("fixtures/energy.tickwave");
  const l = { info: r.info, source: r as unknown as Source };
  const [V, I] = ["V", "I"].map((name) => r.info.channels.findIndex((c) => c.name === name));
  let before = 0;
  for (const span of [{ start: 0, end: r.info.length }, { start: 480_001, end: 1_920_007 }, { start: 1_150_050, end: 1_150_091 }, { start: 1_000_003, end: 1_500_000 }]) {
    for (const index of [V, I]) {
      const { min, max } = await l.source.statistics!(index, span.start, span.end, 1e9);
      for (const value of [min!, max!]) {
        const at = await samplePlace(l, index, span, value);
        assert.equal(at, await scanned(l, index, span, value), `${value} of ${r.info.channels[index].name} in [${span.start}, ${span.end})`);
        assert.ok(at !== null);
        if (at < span.start) before++;
      }
    }
  }
  assert.ok(before > 0, "a span that starts within its least or greatest sample was among them");
  assert.equal(await samplePlace(l, V, { start: 0, end: 1000 }, 12345), null);
});

test("a long span's greatest is found from its overview, few of its samples read, past a part that has it only over the span's end", async () => {
  // Sample i lies at tick i and reads 0, but one in the parts the overview counts as the last's.
  const [COUNT, PEAK] = [1_000_000, 700_123];
  const c = { kind: "analog", name: "A", unit: "V", end: COUNT, first: 0, period: { num: 1, den: 1 }, count: COUNT, resolution: null } as unknown as AnalogChannel;
  let read = 0;
  const at = (i: number) => (i === PEAK || i === 900_001 ? 5 : 0);
  const source = {
    samples: async (_c: number, start: number, end: number) => {
      read += end - start;
      return { first: start, values: Float64Array.from({ length: Math.min(end, COUNT) - start }, (_, k) => at(start + k)) };
    },
    overview: async (_c: number, from: number, to: number, bucket: number) => {
      const start = Math.floor(from / bucket) * bucket;
      const n = Math.ceil((to - start) / bucket);
      const parts = Array.from({ length: n }, (_, k) => [start + k * bucket, start + (k + 1) * bucket]);
      const holds = parts.map(([a, b]) => [PEAK, 900_001].some((p) => p >= a && p < b));
      return { kind: "analog", start, bucket, min: Float64Array.from({ length: n }, () => 0), max: Float64Array.from(holds, (h) => (h ? 5 : 0)) };
    },
  } as unknown as Source;
  const l = { info: { channels: [c], length: COUNT } as unknown as RecordingInfo, source };
  assert.equal(await samplePlace(l, 0, { start: 10, end: COUNT }, 5), PEAK);
  assert.ok(read < COUNT / 10, `${read} samples read`);
  assert.equal(await samplePlace(l, 0, { start: PEAK + 1, end: 900_001 }, 5), null, "the last part has one past the span's end");
});

test("the shortest and the longest period go to the first of each, on the axis of a source at another rate", () => {
  const c = { kind: "digital", name: "D", map: { origin: 100, offset: 0, m: { num: 12, den: 1 } } } as unknown as DigitalChannel;
  const cycles = { starts: 9, periods: { sourceMin: 40, sourceMax: 90 }, shortestAt: 1000, longestAt: 2000 } as unknown as Cycles;
  const m = mapOf(c);
  assert.deepEqual(periodPlace(c, cycles, "shortest"), { start: axisTick(m, 1000), end: axisTick(m, 1040) });
  assert.deepEqual(periodPlace(c, cycles, "longest"), { start: axisTick(m, 2000), end: axisTick(m, 2090) });
  const { start, end } = periodPlace(c, cycles, "longest")!;
  assert.equal(end - start, 90 * 12);
  assert.equal(periodPlace(c, { starts: 1, periods: null, shortestAt: null, longestAt: null } as unknown as Cycles, "longest"), null);
});

test("a wire stays at a level only where it is known all through, from its start to its end", async () => {
  const l = async (path: string) => {
    const r = await openTickwave(path);
    return { info: r.info, source: r as unknown as Source };
  };
  const stays = async (at: Awaited<ReturnType<typeof l>>, index: number, start: number, end: number) => (await between(at, index, { start, end }, "rise"))?.stays;
  // crates/format/examples/gaps.rs: middle-gap's B is high from 100 to 200 µs, and its A isn't
  // known from 600 to 700.
  const middle = await l("fixtures/middle-gap.tickwave");
  assert.equal(await stays(middle, 1, 0, 100_000), 0);
  assert.equal(await stays(middle, 1, 100_000, 200_000), null, "its first edge is in the span");
  assert.equal(await stays(middle, 1, 100_001, 200_000), 1);
  assert.equal(await stays(middle, 0, 600_001, 611_999), null, "in a gap");
  const { end } = middle.info.channels[1] as DigitalChannel;
  assert.equal(await stays(middle, 1, 900_000, end), 0);
  assert.equal(await stays(middle, 1, 900_000, end + 1), null, "past what it records");
  assert.equal(await between(middle, 1, { start: end, end: end + 10 }, "rise"), null, "after it");
  // leading-gap's A isn't known before 300 µs, and rises at 400.
  const leading = await l("fixtures/leading-gap.tickwave");
  assert.equal(await between(leading, 0, { start: 0, end: 300_000 }, "rise"), null, "before it");
  assert.equal((await between(leading, 0, { start: 0, end: 300_001 }, "rise"))?.stays, null);
});

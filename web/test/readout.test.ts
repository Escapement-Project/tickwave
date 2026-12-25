// The readout's count of the gaps a span meets, for a channel whose gaps its info states and for one
// whose list is in pages (fixtures/paged-gaps.tickwave, written by crates/format/examples/gaps.rs),
// and the period figures a selection's event carries. Expected values are worked by hand, the gaps'
// from the example's rules.

import { test } from "node:test";
import assert from "node:assert/strict";
import { gapsIn, selectedPeriods, valueAt } from "../src/elements/readout.ts";
import { axisTick, mapOf, type AnalogChannel, type RecordingInfo, type Source } from "../src/source.ts";
import { openTickwave } from "../scripts/node-wasm.ts";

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
  // Sample i holds i, a sample a tick of a source shortened by a tenth: samples 0 and 1 lie at 0 and
  // 0.9, both on tick 0, and so two do every ninth tick. The run from sample 40 starts at the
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

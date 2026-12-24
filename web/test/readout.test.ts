// The readout's count of the gaps a span meets, for a channel whose gaps its info states and for one
// whose list is in pages (fixtures/paged-gaps.tickwave, written by crates/format/examples/gaps.rs),
// and the period figures a selection's event carries. Expected values are worked by hand, the gaps'
// from the example's rules.

import { test } from "node:test";
import assert from "node:assert/strict";
import { gapsIn, selectedPeriods } from "../src/elements/readout.ts";
import type { Source } from "../src/source.ts";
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

test("a selection's event gives its periods in the recording's ticks, whole or not", () => {
  const stats = { count: 3, sourceMedian: 1000, sourceMin: 998, sourceMax: 1001, used: 3, runs: 1, sourceSpan: 2999 };
  // 24 MHz on a 1 GHz axis, 125/3 ticks to each of the source's.
  assert.deepEqual(selectedPeriods(stats, { num: 125, den: 3 }), { count: 3, median: 125_000 / 3, min: 124_750 / 3, max: 125_125 / 3, used: 3, runs: 1, span: 374_875 / 3 });
  assert.deepEqual(selectedPeriods({ ...stats, sourceMedian: null }, { num: 1, den: 1 }), { count: 3, median: null, min: 998, max: 1001, used: 3, runs: 1, span: 2999 });
});

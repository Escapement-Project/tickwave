// A span's period figures (readouts.ts `periodStats`, `PeriodCounter`): from a count of each
// distinct period, the figures they always were, a median and Tukey's fences at the sorted
// periods' indices; past `distinctAtMost` distinct periods a few numbers kept exactly, with no
// median and no fence. No period spans a gap. The fixed cases are testdata/view/periods.json's,
// which the Rust view core's tests read too; the drawn ones are held to every period sorted.

import { test } from "node:test";
import assert from "node:assert/strict";
import { clockNote, ONE, periodStats, type GapEnd } from "../src/readouts.ts";
import { sortedStats } from "./sorted-periods.ts";
import { runTable, sourceEdgesOf, statsOf, statsRow } from "./tables.ts";

/** The drawn cases' edges and gap ends, and the draw after them, as crates/view/tests/periods.rs
 * counts its own. */
const [EDGES, GAPS, NEXT] = [130_103, 2_295, 0.6011476516723633];

function rng(seed: number) {
  let s = seed;
  return () => (s = (s * 1103515245 + 12345) % 2 ** 31) / 2 ** 31;
}

/** `periods` periods' edges, low before the first: a rising edge `between(k)` ticks after the
 * one before, each high for a tick. */
function clock(periods: number, between: (k: number) => number): Float64Array {
  const ticks = new Float64Array(2 * periods + 2);
  let t = 100;
  for (let k = 0; k <= periods; k++) {
    ticks[2 * k] = t;
    ticks[2 * k + 1] = t + 1;
    t += between(k);
  }
  return ticks;
}

interface Run {
  readonly from: number;
  readonly step?: number;
  readonly count: number;
  readonly times?: number;
}

/** A table row's `clock`: runs of periods, each `count` periods from `from` up by `step`, the run
 * `times` over. */
function clockOf(runs: readonly Run[]): Float64Array {
  const periods: number[] = [];
  for (const { from, step = 0, count, times = 1 } of runs) {
    for (let r = 0; r < times; r++) for (let k = 0; k < count; k++) periods.push(from + step * k);
  }
  return clock(periods.length, (k) => periods[k]);
}

test("a span's figures from its count of each distinct period are the sorted periods' figures, median and fences and all", () => {
  const r = rng(5);
  let [edges, gaps] = [0, 0];
  for (let i = 0; i < 300; i++) {
    const n = Math.floor(r() * 400);
    // Mostly a clock with jitter, now and then a pause.
    const ticks = clock(n, () => (r() < 0.05 ? 500 + Math.floor(r() * 5000) : 20 + Math.floor(r() * 4)));
    // Now and then a gap's end a tick after a fall, its level either.
    const ends: GapEnd[] = [];
    for (let k = 0; k < n; k++) if (r() < 0.03) ends.push([ticks[2 * k + 1] + 1, r() < 0.5 ? 0 : 1]);
    const level = r() < 0.5 ? 0 : 1;
    const cut = ticks.subarray(Math.floor(r() * 3));
    assert.deepEqual(periodStats({ level, ticks: cut, gapEnds: ends, m: ONE }), sortedStats(level, cut, ends), `case ${i}`);
    edges += cut.length;
    gaps += ends.length;
  }
  // The cases the Rust view core's test draws alike: their edges, gap ends and the draw after them.
  assert.deepEqual([edges, gaps, r()], [EDGES, GAPS, NEXT]);
  // Counts merged batch after batch: a clock of few periods, and one of many distinct ones.
  for (const between of [(k: number) => (k % 100_000 === 7 ? 9_000 : 20 + (k % 3)), (k: number) => 20 + ((k * 7919) % 300_001)]) {
    const ticks = clock(1_000_000, between);
    assert.deepEqual(periodStats({ level: 0, ticks, gapEnds: [], m: ONE }), sortedStats(0, ticks, []));
  }
});

runTable("periods", {
  period_counter: (a) => statsRow(periodStats(sourceEdgesOf(a.clock ? { ...a, ticks: clockOf(a.clock) } : a), a.distinct_at_most)),
  clock_note: (a, { before }) => clockNote(statsOf(a, before)),
});

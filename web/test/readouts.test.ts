// Readouts, from testdata/view/readouts.json, which the Rust view core's tests read too. Its
// expected values are worked by hand from the timebase and the ticks, not by running the code.
// Edges in the period rows are real: identify-swd's SWDIO and SWCLK around the first DPIDR read,
// as an independent decode of the Saleae export printed them.

import { strict as assert } from "node:assert";
import { test } from "node:test";
import {
  clockNote,
  countEdges,
  formatBrief,
  formatBytes,
  formatClockPeriod,
  formatClockRate,
  formatCount,
  formatInterval,
  formatMarks,
  widestMark,
  formatMarksLine,
  formatMarksSaid,
  formatRate,
  formatSourceInterval,
  formatDifference,
  formatTick,
  formatValue,
  measureReading,
  niceStep,
  periodStats,
  plainMs,
  tickPlace,
} from "../src/readouts.ts";
import { ratio, runTable, sourceEdgesOf, statsOf, statsRow } from "./tables.ts";

test("a plain number of milliseconds has the tick's digits, in ASCII", () => {
  const ms = (ticks: number, hz: number, step?: number) => plainMs(ticks, { num: hz, den: 1 }, step === undefined ? undefined : { num: step, den: 1 });
  assert.equal(ms(377_094_557, 1e9), "377.094557");
  assert.equal(ms(-1_500, 1e9), "-0.001500");
  assert.equal(ms(260_038_300, 1e9), "260.038300");
  // A tick of 8 ns, and of 0.5 ns, and a source that times to 100 ns.
  assert.equal(ms(3, 125e6), "0.000024");
  assert.equal(ms(3, 2e9), "0.0000015");
  assert.equal(ms(377_094_557, 1e9, 100), "377.0946");
  assert.equal(plainMs(5, { num: 1, den: 60 }), "300000");
});

test("a scale's marks in one line give the unit once, and one value where the two read alike", () => {
  const line = (...of: Parameters<typeof formatMarksLine>) => formatMarksLine(...of).replaceAll("\u00a0", " ");
  assert.equal(line(3.4, 2.4, -1, "V"), "2.4 to 3.4 V");
  assert.equal(line(0.06, 0, -2, "A"), "0 to 60 mA");
  assert.equal(line(1, -1, 0, "V"), "\u22121 to 1 V");
  assert.equal(line(3.3, 3.3, -1, "V"), "3.3 V");
});

/** A row's step, `[num, den]`, or the readouts' default where it gives none. */
const step = (a: { step?: [number, number] }) => (a.step ? ratio(a.step) : undefined);

/** A row's `m`: how many of the recording's ticks one of the source's lasts, 1 where it gives none. */
const m = (a: { m?: [number, number] }) => ratio(a.m ?? [1, 1]);

runTable("readouts", {
  tick_place: (a) => tickPlace(ratio(a.timebase), step(a)),
  format_interval: (a) => formatInterval(a.ticks, ratio(a.timebase), step(a)),
  format_brief: (a) => formatBrief(a.ticks, ratio(a.timebase), step(a)),
  format_source_interval: (a) => formatSourceInterval(a.ticks, ratio(a.timebase), m(a)),
  format_bytes: (a) => formatBytes(a.n),
  nice_step: (a) => niceStep(a.x),
  format_rate: (a) => formatRate(a.periods, a.span, ratio(a.timebase), a.runs, step(a)),
  period_stats: (a) => statsRow(periodStats(sourceEdgesOf(a))),
  format_clock_rate: (a, { before }) => formatClockRate(statsOf(a, before), ratio(a.timebase), m(a)),
  format_clock_period: (a, { before }) => formatClockPeriod(statsOf(a, before), ratio(a.timebase), m(a)),
  clock_note: (a, { before }) => clockNote(statsOf(a, before)),
  format_tick: (a) => formatTick(ratio(a.timebase), ratio(a.m)),
  format_difference: (a) => formatDifference(a.a, a.b, a.resolution, a.unit, a.significant),
  format_value: (a) => formatValue(a.value, a.resolution, a.unit, a.significant),
  count_edges: (a) => countEdges(a.ticks, a.start, a.end),
  format_count: (a) => formatCount(a.n),
  format_marks: (a) => formatMarks(a.top, a.bottom, a.place, a.unit),
  widest_mark: (a) => widestMark(a.unit),
  format_marks_said: (a) => formatMarksSaid(a.top, a.bottom, a.place, a.unit),
  measure_reading: (a) => measureReading(a.what, sourceEdgesOf(a), ratio(a.timebase)),
});

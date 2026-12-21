// Readouts, from testdata/view/readouts.json, which the Rust view core's tests read too. Its
// expected values are worked by hand from the timebase and the ticks, not by running the code.
// Edges in the period rows are real: identify-swd's SWDIO and SWCLK around the first DPIDR read,
// as an independent decode of the Saleae export printed them.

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
  formatMarksSaid,
  formatRate,
  formatSourceInterval,
  formatValue,
  measureReading,
  niceStep,
  periodStats,
  ONE,
  tickPlace,
  type PeriodStats,
} from "../src/readouts.ts";
import { ratio, runTable } from "./tables.ts";

/** A row's step, `[num, den]`, or the readouts' default where it gives none. */
const step = (a: { step?: [number, number] }) => (a.step ? ratio(a.step) : undefined);

/** The stats a `then` row reads: the row before's result, or its own `stats`. */
const stats = (a: { stats?: PeriodStats }, before: unknown) => (before ?? a.stats) as PeriodStats;

runTable("readouts", {
  tick_place: (a) => tickPlace(ratio(a.timebase), step(a)),
  format_interval: (a) => formatInterval(a.ticks, ratio(a.timebase), step(a)),
  format_brief: (a) => formatBrief(a.ticks, ratio(a.timebase), step(a)),
  format_source_interval: (a) => formatSourceInterval(a.ticks, ratio(a.timebase), ratio(a.m)),
  format_bytes: (a) => formatBytes(a.n),
  nice_step: (a) => niceStep(a.x),
  format_rate: (a) => formatRate(a.periods, a.span, ratio(a.timebase), a.runs, step(a)),
  period_stats: (a) => periodStats(a.level, a.ticks, a.gap_ends ?? []),
  format_clock_rate: (a, { before }) => formatClockRate(stats(a, before), ratio(a.timebase), step(a)),
  format_clock_period: (a, { before }) => formatClockPeriod(stats(a, before), ratio(a.timebase), step(a)),
  clock_note: (a, { before }) => clockNote(stats(a, before)),
  format_value: (a) => formatValue(a.value, a.resolution, a.unit, a.significant),
  count_edges: (a) => countEdges(a.ticks, a.start, a.end),
  format_count: (a) => formatCount(a.n),
  format_marks: (a) => formatMarks(a.top, a.bottom, a.place, a.unit),
  widest_mark: (a) => widestMark(a.unit),
  format_marks_said: (a) => formatMarksSaid(a.top, a.bottom, a.place, a.unit),
  measure_reading: (a) => measureReading(a.what, a.level, a.ticks, a.gap_ends ?? [], ratio(a.timebase), step(a) ?? ONE),
});

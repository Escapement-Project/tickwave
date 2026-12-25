// Readouts: times, rates and values shown with the digits their source supports and no more. The rules
// are Rust's (crates/view/src/readouts.rs).

import type { MeasureKind } from "./annotations.ts";
import { rules } from "./rules.ts";
import type { Ratio } from "./source.ts";
import { lowerBound } from "./search.ts";

/** One tick of the recording's: a reading of one source's own rate. */
export const ONE: Ratio = { num: 1, den: 1 };

/**
 * An interval of a whole number of ticks: 1234567 ticks at 1 GS/s is 1.234567 ms. `step` is the
 * ticks one tick of the reading's source spans (`readingStep`), where a merged recording ticks
 * finer than its sources: the last digit sits at the source's tick.
 */
export function formatInterval(ticks: number, timebase: Ratio, step: Ratio = ONE): string {
  return rules().formatInterval(ticks, timebase.num, timebase.den, step.num, step.den);
}

/** `formatInterval` of a number of ticks that need not be whole, as a crowded pixel's time is where
 * an end of the channel's data cuts it. */
export function formatPartInterval(ticks: number, timebase: Ratio, step: Ratio): string {
  return rules().formatPartInterval(ticks, timebase.num, timebase.den, step.num, step.den);
}

/**
 * An interval of `ticks` of a source's own ticks, each `m` of the recording's, to the digit of
 * the source's tick: a channel's move or kept span, which its header states in its source's ticks.
 */
export function formatSourceInterval(ticks: number, timebase: Ratio, m: Ratio): string {
  return rules().formatSourceInterval(ticks, timebase.num, timebase.den, m.num, m.den);
}

/**
 * An interval to three significant figures, for a summary line: 927888190 ticks at 1 GS/s is
 * 928 ms. Never finer than one tick.
 */
export function formatBrief(ticks: number, timebase: Ratio, step: Ratio = ONE): string {
  return rules().formatBrief(ticks, timebase.num, timebase.den, step.num, step.den);
}

/**
 * The mean rate over `periods` periods that together span `span` ticks, in Hz with an SI prefix.
 *
 * The digits: each edge is recorded at the first sample after it, so an edge's tick is late by
 * less than one tick, and a span between two edges is wrong by less than one tick. Over `runs`
 * separate runs of periods the total is wrong by less than `runs` ticks, so the rate
 * f = periods / span is uncertain by about f × runs / span. The last digit shown is at the largest
 * power of ten not larger than that uncertainty. A single period of 40 ns is 25 MHz give or take
 * 0.6 MHz, so it shows 25.0 MHz; the mean over 1000 such periods in one run shows 25.0000 MHz.
 */
export function formatRate(periods: number, span: number, timebase: Ratio, runs = 1, step: Ratio = ONE): string | null {
  return rules().formatRate(periods, span, timebase.num, timebase.den, runs, step.num, step.den) ?? null;
}

/**
 * `formatRate` over `span` of a source's own ticks, each `m` of the recording's: a rate read within
 * one channel. The span is wrong by less than `runs` of the source's ticks.
 */
export function formatSourceRate(periods: number, span: number, timebase: Ratio, runs: number, m: Ratio): string | null {
  return rules().formatSourceRate(periods, span, timebase.num, timebase.den, runs, m.num, m.den) ?? null;
}

/**
 * The mean of `periods` periods that together span `span` of a source's own ticks, each `m` of the
 * recording's. By `formatRate`'s rule the span is wrong by less than `runs` ticks, so the mean is
 * uncertain by runs / periods ticks, and may carry digits finer than one tick.
 */
export function formatSourceMeanPeriod(periods: number, span: number, timebase: Ratio, runs: number, m: Ratio): string | null {
  return rules().formatSourceMeanPeriod(periods, span, timebase.num, timebase.den, runs, m.num, m.den) ?? null;
}

/**
 * A value of an analog channel, to the digit of one code step (`resolution`), and to `significant`
 * figures where the channel states them, whichever is coarser. A source that stored floating-point
 * values states no resolution, and gets four significant figures unless it states otherwise.
 */
export function formatValue(value: number, resolution: number | null, unit: string, significant?: number): string {
  return rules().formatValue(value, resolution, unit, significant);
}

/** How far `b` lies from `a`, two values of an analog channel, to no finer a place than either reads
 * to (`formatValue`, whose arguments the others are). */
export function formatDifference(a: number, b: number, resolution: number | null, unit: string, significant?: number): string {
  return rules().formatDifference(a, b, resolution, unit, significant);
}

/** How long one of a source's ticks lasts, `m` of the recording's. The header states it as a ratio, so
 * it isn't read to a tick: four figures, or fewer where those say it exactly, 2.5 ns at 400 MHz. */
export function formatTick(timebase: Ratio, m: Ratio): string {
  return rules().formatTick(timebase.num, timebase.den, m.num, m.den);
}

export function formatCount(n: number): string {
  return rules().formatCount(n);
}

/** The most distinct periods a span's figures count, each value with how many times it occurs:
 * past it they keep a few numbers, however many periods the span holds. A clock's periods take
 * few values, so this is far past any clock's. */
export const DISTINCT_AT_MOST = 2 ** 21;

/** The most edges a span's periods take from a reader at once, so the memory they hold stays
 * bounded however long the span. */
export const PIECE_EDGES = 2 ** 20;

/** The periods of a digital channel's running clock (ANNOTATIONS.md, "Measures"), its times in the
 * channel's source's ticks, each `m` of the recording's (FORMAT.md, "Sources"):
 * `formatSourceInterval` writes one. */
export interface PeriodStats {
  /** Periods between consecutive rising edges. */
  readonly count: number;
  /** The median of an even count is the lower middle, so it is a period that occurred. Null past
   * `DISTINCT_AT_MOST` distinct periods. */
  readonly sourceMedian: number | null;
  readonly sourceMin: number;
  readonly sourceMax: number;
  /**
   * The running clock: the periods inside Tukey's fences (ANNOTATIONS.md, "Measures"). The fences
   * keep a clock's jitter and quantisation, and drop pauses and stretched cycles that occur in
   * fewer than a quarter of the periods. `used` periods, in `runs` runs of consecutive periods,
   * summing to `sourceSpan` ticks; a gap ends a run. Past `DISTINCT_AT_MOST` distinct periods no
   * fence is set: every period, in a run between each two gaps.
   */
  readonly used: number;
  readonly runs: number;
  readonly sourceSpan: number;
}

/** A gap's end: the source tick where the level is known again, and the level from there. */
export type GapEnd = readonly [tick: number, level: 0 | 1];

/** A digital channel's edges over a span in its source's ticks, as `sourceEdges` in source.ts
 * reads them. */
export interface SourceEdges {
  /** The level before the first edge. */
  readonly level: 0 | 1;
  readonly ticks: ArrayLike<number>;
  /** The ends of the span's gaps, in order. */
  readonly gapEnds: readonly GapEnd[];
  /** How many of the recording's ticks one of the source's lasts. */
  readonly m: Ratio;
}

/**
 * Periods measured rising edge to rising edge: no period spans a gap. Null when there are fewer
 * than two rising edges with no gap between them. Past `distinctAtMost` distinct periods
 * (`PeriodCounter`) the median is null and no fence is set.
 */
export function periodStats({ level, ticks, gapEnds }: SourceEdges): PeriodStats | null {
  const s = rules().periodStats(level === 1, Float64Array.from(ticks), Float64Array.from(gapEnds.flat()));
  if (!s) return null;
  const [count, median, sourceMin, sourceMax, used, runs, sourceSpan] = s;
  return { count, sourceMedian: Number.isNaN(median) ? null : median, sourceMin, sourceMax, used, runs, sourceSpan };
}

/** The running clock's rate, with its digits, `m` the channel's source's. */
export function formatClockRate(s: PeriodStats, timebase: Ratio, m: Ratio): string {
  return formatSourceRate(s.used, s.sourceSpan, timebase, s.runs, m)!;
}

/** The running clock's period, as `formatClockRate`. */
export function formatClockPeriod(s: PeriodStats, timebase: Ratio, m: Ratio): string {
  return formatSourceMeanPeriod(s.used, s.sourceSpan, timebase, s.runs, m)!;
}

/**
 * "mean of 31 of 32 periods", "mean of 7 periods" when it kept them all, "one of 7 periods", "one
 * period"; past `DISTINCT_AT_MOST` distinct periods, "mean of 3,000,000 periods: no median, and
 * pauses not set aside, past 2,097,152 distinct periods".
 */
export function clockNote(s: PeriodStats): string {
  return rules().clockNote(s.count, s.used, s.sourceMedian !== null);
}

/** Edges in [start, end) of an ascending tick array. */
export function countEdges(ticks: ArrayLike<number>, start: number, end: number): number {
  return Math.max(0, lowerBound(ticks, end) - lowerBound(ticks, start));
}

/**
 * A value range's two marks, each a multiple of 10^place (an axis's labels), in the one unit the
 * larger magnitude picks, so both read alike: 0 to 2.0 mA is "2.0 mA" and "0.0 mA". Both read
 * `PAST` where either one's arithmetic passes the range of an i128.
 */
export function formatMarks(top: number, bottom: number, place: number, unit: string): [string, string] {
  const [t, b] = rules().formatMarks(top, bottom, place, unit);
  return [t, b];
}

/** The widest a scale's mark in `unit` reads, which a names column keeps room for whatever range
 * the scale shows, so a zoom, a move or a fit of it leaves the plot where it is. */
export function widestMark(unit: string): string {
  return rules().widestMark(unit);
}

/** What a scale's marks say, as its accessible name reads them: "{bottom} to {top}", each as
 * `formatMarks` reads it, or the one value where the two meet. */
export function formatMarksSaid(top: number, bottom: number, place: number, unit: string): string {
  return rules().formatMarksSaid(top, bottom, place, unit);
}

export interface Reading {
  readonly value: string;
  readonly note: string;
}

/**
 * A `measure` reading (ANNOTATIONS.md, "Measures") over a span's edges. `rate` and `period` read the
 * running clock; `duration` the time from the first edge to the last, of either polarity. Null when
 * the span has too few edges to say anything.
 */
export function measureReading(what: MeasureKind, edges: SourceEdges, timebase: Ratio): Reading | null {
  const { level, ticks, gapEnds, m } = edges;
  const read = rules().measureReading(what, level === 1, Float64Array.from(ticks), Float64Array.from(gapEnds.flat()), Float64Array.of(timebase.num, timebase.den), Float64Array.of(m.num, m.den));
  return read ? { value: read[0], note: read[1] } : null;
}

/** A download size: 4828 bytes is 4.7 KiB. */
export function formatBytes(n: number): string {
  return rules().formatBytes(n);
}

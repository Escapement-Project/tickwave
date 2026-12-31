// Readouts: times, rates and values shown with the digits their source supports and no more.
//
// Arithmetic is exact (BigInt rationals), so a digit count never depends on how a float happened
// to round. A number is shown by rounding it at a "place", a power of ten; the place is chosen
// from the number's resolution, and the unit from the rounded number's magnitude.
//
// Every number on the way is held to the range of a 128-bit signed integer, as the view core's
// readouts hold theirs: a figure whose arithmetic would pass it reads `PAST`. The steps held are
// an f64's numerator or denominator, a rounding's scaled numerator or denominator, and the
// products a rate or a mean period places its digits by. A rounding's quotient, at most its
// scaled numerator, never passes it.

import type { MeasureKind } from "./annotations.ts";
import type { Ratio } from "./source.ts";
import { lowerBound } from "./search.ts";
import { tr, trN } from "./tr.ts";

export const NBSP = " ";
export const MINUS = "−";
/** What a figure reads where a step of its arithmetic would pass the range of an i128. */
export const PAST = "\u2013";

const I128_MAX = (1n << 127n) - 1n;
const I128_MIN = -(1n << 127n);

/** Thrown by a step past the range of an i128, and caught where a figure is written. */
class Past extends Error {}

/** `x`, where it lies in the range of an i128. */
function held(x: bigint): bigint {
  if (x > I128_MAX || x < I128_MIN) throw new Past();
  return x;
}

/** `write()`, or `past` where a step of it passes the range of an i128. */
function figure<T>(write: () => T, past: T): T {
  try {
    return write();
  } catch (e) {
    if (e instanceof Past) return past;
    throw e;
  }
}

export interface Unit {
  readonly exp: number;
  readonly name: string;
}

export const TIME_UNITS: readonly Unit[] = [
  { exp: 0, name: "s" },
  { exp: -3, name: "ms" },
  { exp: -6, name: "µs" },
  { exp: -9, name: "ns" },
  { exp: -12, name: "ps" },
];

export const RATE_UNITS: readonly Unit[] = [
  { exp: 9, name: "GHz" },
  { exp: 6, name: "MHz" },
  { exp: 3, name: "kHz" },
  { exp: 0, name: "Hz" },
];

/** SI prefixes, largest first (escapement-tickwave-format's `units`). */
const PREFIXES: readonly [number, string][] = [[9, "G"], [6, "M"], [3, "k"], [0, ""], [-3, "m"], [-6, "µ"], [-9, "n"], [-12, "p"]];

/** The units a prefix is read off: the `p` of `psi` and the `m` of `mol` aren't prefixes. */
const PREFIXED = new Set(["A", "V", "W", "Ω", "Hz", "s", "m", "g", "N", "Pa", "J", "C", "F", "H", "T", "G", "K", "°C", "Wh", "Ah", "bar"]);

/** The power of ten a unit's prefix stands for, and the unit without it: `mA` is `[-3, "A"]`. */
function splitUnit(unit: string): [number, string] {
  const [head] = unit.split(/[/·]/, 1);
  if (head === "pH" || head === "Gs" || PREFIXED.has(head)) return [0, unit];
  const found = [...PREFIXES, [-6, "u"] as const, [-6, "\u03bc"] as const].find(([exp, p]) => exp !== 0 && head.startsWith(p) && PREFIXED.has(head.slice(p.length)));
  return found ? [found[0], unit.slice(found[1].length)] : [0, unit];
}

/** A value's unit under each SI prefix, largest first. One that has a prefix already gives it up:
 * thousandths of `mA` are `µA`. */
export function prefixedUnits(unit: string): Unit[] {
  const [has, base] = splitUnit(unit);
  return PREFIXES.map(([exp, prefix]) => ({ exp: exp - has, name: prefix + base }));
}

function big(x: number): bigint {
  if (!Number.isSafeInteger(x)) throw new RangeError(`${x} is not a safe integer`);
  return BigInt(x);
}

function pow10(e: number): bigint {
  return 10n ** BigInt(e);
}

/** Exactly the decimal a finite number prints as, as a fraction n / d with d > 0, each held to
 * the range of an i128. */
export function rational(x: number): [bigint, bigint] {
  const m = /^(-?)(\d+)(?:\.(\d+))?(?:e([+-]?\d+))?$/.exec(String(x));
  if (!m) throw new RangeError(`${x} is not finite`);
  const [, sign, int, frac = "", exp = "0"] = m;
  let n = BigInt(int + frac);
  const e = Number(exp) - frac.length;
  let d = 1n;
  if (e >= 0) n = held(n * pow10(e));
  else d = held(pow10(-e));
  return [sign ? -n : n, d];
}

/** n/d compared with 10^p: negative, zero or positive. Requires n, d > 0. */
function cmpPow10(n: bigint, d: bigint, p: number): number {
  const [a, b] = p >= 0 ? [n, d * pow10(p)] : [n * pow10(-p), d];
  return a < b ? -1 : a > b ? 1 : 0;
}

/** The exponent of the largest power of ten not larger than n/d, for n/d > 0. */
export function placeOf(n: bigint, d: bigint): number {
  if (n <= 0n || d <= 0n) throw new RangeError("placeOf needs a positive ratio");
  // The difference in digit counts is the place or one above it, never below.
  let p = n.toString().length - d.toString().length;
  if (cmpPow10(n, d, p) < 0) p--;
  return p;
}

/** n / (d * 10^p), rounded to an integer, halves away from zero. Requires d > 0. d * 10^p and
 * n * 10^-p are held to the range of an i128. */
export function roundAt(n: bigint, d: bigint, p: number): bigint {
  const [a, b] = p >= 0 ? [n, held(d * pow10(p))] : [held(n * pow10(-p)), d];
  const neg = a < 0n;
  const abs = neg ? -a : a;
  const q = (2n * abs + b) / (2n * b);
  return neg ? -q : q;
}

function digitsAt(scaled: bigint, p: number, unit: Unit): string {
  const neg = scaled < 0n;
  let s = (neg ? -scaled : scaled).toString();
  if (p >= unit.exp) {
    if (s !== "0") s += "0".repeat(p - unit.exp);
  } else {
    const decimals = unit.exp - p;
    s = s.padStart(decimals + 1, "0");
    s = `${s.slice(0, -decimals)}.${s.slice(-decimals)}`;
  }
  return `${neg ? MINUS : ""}${s}${NBSP}${unit.name}`;
}

/** The unit for `scaled` × 10^p: the largest not above its magnitude. */
export function unitFor(scaled: bigint, p: number, units: readonly Unit[]): Unit {
  const abs = scaled < 0n ? -scaled : scaled;
  if (abs === 0n) return units.find((u) => u.exp <= p) ?? units[units.length - 1];
  for (const u of units) {
    const step = u.exp - p;
    if (step <= 0 || abs >= pow10(step)) return u;
  }
  return units[units.length - 1];
}

/** `scaled` × 10^p, in `unit` or the unit its magnitude picks. */
export function formatScaled(scaled: bigint, p: number, units: readonly Unit[], unit?: Unit): string {
  return digitsAt(scaled, p, unit ?? unitFor(scaled, p, units));
}

/** A figure as it is shown, "43.17 mA", as a plain number of the unit named `to` in ASCII: the
 * digits shown, their point moved. Both units are among `units`. */
export function plainFigure(shown: string, units: readonly Unit[], to: string): string {
  const [digits, name] = shown.split(NBSP);
  const [from, into] = [name, to].map((n) => units.find((u) => u.name === n)!);
  const [, sign, whole, part = ""] = /^(\D?)(\d+)(?:\.(\d+))?$/.exec(digits)!;
  const places = part.length - (from.exp - into.exp);
  const all = (whole + part + "0".repeat(Math.max(0, -places))).padStart(places + 1, "0");
  const point = all.length - Math.max(0, places);
  const n = all.slice(0, point).replace(/^0+(?=\d)/, "");
  return `${sign ? "-" : ""}${n}${places > 0 ? `.${all.slice(point)}` : ""}`;
}

/** One tick of the recording's: a reading of one source's own rate. */
export const ONE: Ratio = { num: 1, den: 1 };

/**
 * The place of one tick: the largest power of ten not larger than a tick's length. An interval
 * is a whole number of ticks, so its last digit sits here. At 1 GS/s that is 1 ns; at 200 kS/s
 * (5 us) it is 1 us, and every interval is then exact at that place. `step` is the ticks one tick
 * of the reading's source spans, its `m` (FORMAT.md, "Times"): a ratio where a source's tick is
 * not a whole number of the recording's.
 */
export function tickPlace(timebase: Ratio, step: Ratio = ONE): number {
  return placeOf(big(timebase.den) * big(step.num), big(timebase.num) * big(step.den));
}

/**
 * An interval of a whole number of ticks: 1234567 ticks at 1 GS/s is 1.234567 ms. `step` is the
 * ticks one tick of the reading's source spans (`readingStep`), where a merged recording ticks
 * finer than its sources: the last digit sits at the source's tick.
 */
export function formatInterval(ticks: number, timebase: Ratio, step: Ratio = ONE): string {
  const p = tickPlace(timebase, step);
  return figure(() => formatScaled(roundAt(held(big(ticks) * big(timebase.den)), big(timebase.num), p), p, TIME_UNITS), PAST);
}

/** `formatInterval` as a plain number of milliseconds in ASCII, for a file a spreadsheet reads
 * (escapement-tickwave-view's `plain_interval`). */
export function plainMs(ticks: number, timebase: Ratio, step: Ratio = ONE): string {
  const p = tickPlace(timebase, step);
  const ms = TIME_UNITS.find((u) => u.name === "ms");
  return figure(() => formatScaled(roundAt(held(big(ticks) * big(timebase.den)), big(timebase.num), p), p, TIME_UNITS, ms).slice(0, -`${NBSP}ms`.length).replace(MINUS, "-"), PAST);
}

/** `formatInterval` of a number of ticks that need not be whole, as a crowded pixel's time is where
 * an end of the channel's data cuts it. */
export function formatPartInterval(ticks: number, timebase: Ratio, step: Ratio): string {
  const p = tickPlace(timebase, step);
  return figure(() => {
    const [n, d] = rational(ticks);
    return formatScaled(roundAt(held(n * big(timebase.den)), held(d * big(timebase.num)), p), p, TIME_UNITS);
  }, PAST);
}

/**
 * An interval of `ticks` of a source's own ticks, each `m` of the recording's, to the digit of
 * the source's tick: a channel's move or kept span, which its header states in its source's ticks.
 */
export function formatSourceInterval(ticks: number, timebase: Ratio, m: Ratio): string {
  const p = tickPlace(timebase, m);
  return figure(() => formatScaled(roundAt(held(big(ticks) * big(m.num) * big(timebase.den)), held(big(m.den) * big(timebase.num)), p), p, TIME_UNITS), PAST);
}

/**
 * An interval to three significant figures, for a summary line: 927888190 ticks at 1 GS/s is
 * 928 ms. Never finer than one tick.
 */
export function formatBrief(ticks: number, timebase: Ratio, step: Ratio = ONE): string {
  const n = big(Math.abs(ticks)) * big(timebase.den);
  const d = big(timebase.num);
  const tick = tickPlace(timebase, step);
  if (n === 0n) return formatScaled(0n, tick, TIME_UNITS);
  return figure(() => {
    let p = Math.max(placeOf(held(n), d) - 2, tick);
    let scaled = roundAt(n, d, p);
    // Rounding up can add a digit (999.6 ms to 1000 ms): one place coarser then.
    if (scaled >= 1000n) scaled = roundAt(n, d, ++p);
    return formatScaled(ticks < 0 ? -scaled : scaled, p, TIME_UNITS);
  }, PAST);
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
  if (periods <= 0 || span <= 0 || runs <= 0) return null;
  return figure(() => {
    const n = held(big(periods) * big(timebase.num));
    const d = held(big(span) * big(timebase.den));
    // Each run's span is wrong by less than one tick of the source: `step` of these ticks.
    const p = placeOf(held(n * big(runs) * big(step.num)), held(d * big(span) * big(step.den)));
    return formatScaled(roundAt(n, d, p), p, RATE_UNITS);
  }, PAST);
}

/**
 * `formatRate` over `span` of a source's own ticks, each `m` of the recording's: a rate read within
 * one channel. The span is wrong by less than `runs` of the source's ticks.
 */
export function formatSourceRate(periods: number, span: number, timebase: Ratio, runs: number, m: Ratio): string | null {
  if (periods <= 0 || span <= 0 || runs <= 0) return null;
  return figure(() => {
    const n = held(big(periods) * big(timebase.num) * big(m.den));
    const d = held(big(span) * big(timebase.den) * big(m.num));
    const p = placeOf(held(n * big(runs)), held(d * big(span)));
    return formatScaled(roundAt(n, d, p), p, RATE_UNITS);
  }, PAST);
}

/**
 * The mean of `periods` periods that together span `span` of a source's own ticks, each `m` of the
 * recording's. By `formatRate`'s rule the span is wrong by less than `runs` ticks, so the mean is
 * uncertain by runs / periods ticks, and may carry digits finer than one tick.
 */
export function formatSourceMeanPeriod(periods: number, span: number, timebase: Ratio, runs: number, m: Ratio): string | null {
  if (periods <= 0 || span <= 0 || runs <= 0) return null;
  return figure(() => {
    const n = held(big(span) * big(timebase.den) * big(m.num));
    const d = held(big(periods) * big(timebase.num) * big(m.den));
    const p = placeOf(held(big(runs) * big(m.num) * big(timebase.den)), d);
    return formatScaled(roundAt(n, d, p), p, TIME_UNITS);
  }, PAST);
}

/** The place of one code step, or null where `resolution` states none. */
function stepPlace(resolution: number | null): number | null {
  if (resolution === null || !(resolution > 0)) return null;
  if (!Number.isFinite(resolution)) throw new RangeError(`${resolution} is not finite`);
  return placeOf(...rational(resolution));
}

/**
 * The place the value n/d reads to: that of one code step, `step`, or of the last of its
 * `significant` figures, whichever is coarser. Without a step it gets four figures unless it states
 * otherwise. Zero has no leading digit to count figures from: it keeps to the code step where there
 * is one.
 */
function valuePlace(n: bigint, d: bigint, step: number | null, significant?: number): number {
  const figures = significant ?? (step === null ? 4 : undefined);
  if (figures === undefined || n === 0n) return step ?? 0;
  const p = placeOf(n < 0n ? -n : n, d) - (figures - 1);
  if (step !== null && step > p) return step;
  // Rounding up can add a figure (0.99996 to 1.0000): one place coarser then.
  const scaled = roundAt(n, d, p);
  return (scaled < 0n ? -scaled : scaled) >= pow10(figures) ? p + 1 : p;
}

/**
 * A value of an analog channel, to the digit of one code step (`resolution`), and to `significant`
 * figures where the channel states them, whichever is coarser. A source that stored floating-point
 * values states no resolution, and gets four significant figures unless it states otherwise.
 */
export function formatValue(value: number, resolution: number | null, unit: string, significant?: number): string {
  if (!Number.isFinite(value)) throw new RangeError(`${value} is not finite`);
  return figure(() => {
    const [n, d] = rational(value);
    const p = valuePlace(n, d, stepPlace(resolution), significant);
    return formatScaled(roundAt(n, d, p), p, prefixedUnits(unit));
  }, PAST);
}

/** How far `b` lies from `a`, two values of an analog channel, to no finer a place than either reads
 * to (`formatValue`, whose arguments the others are). */
export function formatDifference(a: number, b: number, resolution: number | null, unit: string, significant?: number): string {
  if (!Number.isFinite(a) || !Number.isFinite(b)) throw new RangeError(`${a} or ${b} is not finite`);
  return figure(() => {
    const step = stepPlace(resolution);
    // A zero without a step has no place of its own.
    const places = [a, b].map(rational).filter(([n]) => n !== 0n || step !== null).map(([n, d]) => valuePlace(n, d, step, significant));
    const p = places.length > 0 ? Math.max(...places) : 0;
    if (!Number.isFinite(b - a)) throw new Past();
    return formatScaled(roundAt(...rational(b - a), p), p, prefixedUnits(unit));
  }, PAST);
}

/** How long one of a source's ticks lasts, `m` of the recording's. The header states it as a ratio, so
 * it isn't read to a tick: four figures, or fewer where those say it exactly, 2.5 ns at 400 MHz. */
export function formatTick(timebase: Ratio, m: Ratio): string {
  return figure(() => {
    const [n, d] = [held(big(m.num) * big(timebase.den)), held(big(m.den) * big(timebase.num))];
    let p = valuePlace(n, d, null);
    let scaled = roundAt(n, d, p);
    for (; scaled % 10n === 0n; p++) scaled /= 10n;
    return formatScaled(scaled, p, TIME_UNITS);
  }, PAST);
}

/** A whole number with its commas. By hand, as making an `Intl.NumberFormat` holds a page up for
 * longer than all the rest of the script's start. */
export function formatCount(n: number): string {
  return String(n).replace(/\B(?=(\d{3})+$)/g, ",");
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

/** Which of a digital channel's cycles are asked for: from rise to rise or from fall to fall, those
 * that start in [start, end), and the periods of those that close before `closing`. */
export interface CyclesAsk {
  readonly from: "rise" | "fall";
  readonly start: number;
  readonly end: number;
  readonly closing: number;
}

export interface Cycles {
  /** How many of the edges a cycle starts at lie in the span. */
  readonly starts: number;
  /** Null where fewer than two such edges come with no gap between them. */
  readonly periods: PeriodStats | null;
  /** Where the first of the shortest periods starts, and the first of the longest, in the channel's
   * source's ticks. */
  readonly shortestAt: number | null;
  readonly longestAt: number | null;
}

/** A gap's end: the source tick where the level is known again, and the level from there. */
export type GapEnd = readonly [tick: number, level: 0 | 1];

/** A sorted list of distinct periods and how many times each occurs. */
interface Counts {
  values: Float64Array;
  counts: Float64Array;
  length: number;
}

/** The distinct periods a counter tallies as they come, before any batch: a clock's few. */
const HOT = 8;

/** `periods[0, n)`, sorted in place, as distinct values and their counts. */
function counted(periods: Float64Array, n: number): Counts {
  const sorted = periods.subarray(0, n).sort();
  const values = new Float64Array(n);
  const counts = new Float64Array(n);
  let length = 0;
  for (let i = 0; i < n; i++) {
    if (length > 0 && values[length - 1] === sorted[i]) counts[length - 1]++;
    else {
      values[length] = sorted[i];
      counts[length++] = 1;
    }
  }
  return { values, counts, length };
}

/** Two sorted lists of distinct values and counts, as one. */
function merged(a: Counts, b: Counts): Counts {
  const values = new Float64Array(a.length + b.length);
  const counts = new Float64Array(a.length + b.length);
  let [i, j, length] = [0, 0, 0];
  while (i < a.length || j < b.length) {
    if (j === b.length || (i < a.length && a.values[i] < b.values[j])) {
      values[length] = a.values[i];
      counts[length++] = a.counts[i++];
    } else if (i === a.length || b.values[j] < a.values[i]) {
      values[length] = b.values[j];
      counts[length++] = b.counts[j++];
    } else {
      values[length] = a.values[i];
      counts[length++] = a.counts[i++] + b.counts[j++];
    }
  }
  return { values, counts, length };
}

/**
 * A span's periods, rising edge to rising edge, in two passes over its edges in order, as a
 * reader that walks a span's blocks without joining their edges takes them. The first counts each
 * distinct period, a batch at a time, sorted and merged: from the counts come the median and
 * Tukey's fences, at their indices among the periods sorted. The second, given the fences
 * (`fences`), finds the periods inside them in order: how many, in how many runs, and their sum.
 * Past `distinctAtMost` distinct periods the counts are dropped, no second pass is wanted, and only
 * the count, least, most, sum and runs are kept. Each gap's end in the span goes to `gap`, in order
 * with the edges, in both passes: no period spans a gap. Edges are given in the channel's source's
 * ticks.
 */
export class PeriodCounter {
  readonly #level: 0 | 1;
  readonly #distinctAtMost: number;
  #rising: boolean;
  #last = NaN;
  #count = 0;
  #min = Infinity;
  #max = -Infinity;
  /** The periods' sum, and how many runs between gaps they came in: a period since the last gap
   * when `#inRun`. */
  #sum = 0;
  #runs = 0;
  #inRun = false;
  /** The periods since the last merge, and the counts merged so far: null past the cap. */
  #batch = new Float64Array(1 << 16);
  #held = 0;
  /** Up to `HOT` distinct periods since the last merge, each with its count, kept out of the
   * batch; `#hit` the one the last period was. */
  readonly #hot = new Float64Array(HOT);
  readonly #hotCounts = new Float64Array(HOT);
  #hotLength = 0;
  #hit = 0;
  #counts: Counts | null = { values: new Float64Array(0), counts: new Float64Array(0), length: 0 };
  /** The second pass's state, once `fences` gave the fences. */
  #fence: { lo: number; hi: number; rising: boolean; last: number; inRun: boolean; used: number; runs: number; span: number } | null = null;

  /** `level` is the level before the first edge. */
  constructor(level: 0 | 1, distinctAtMost = DISTINCT_AT_MOST) {
    this.#level = level;
    this.#rising = level === 0;
    this.#distinctAtMost = distinctAtMost;
  }

  /** The first pass's next edge. */
  edge(tick: number): void {
    if (this.#rising) {
      if (!Number.isNaN(this.#last)) this.#period(tick - this.#last);
      this.#last = tick;
    }
    this.#rising = !this.#rising;
  }

  /** A gap's end, in order with the edges, at the same place in both passes: the level is `level`
   * from there, and the last rising edge before the gap starts no period. A gap end and an edge
   * never share a tick: no edge lies at a gap's end (FORMAT.md, "Gaps"). */
  gap(level: 0 | 1): void {
    const f = this.#fence;
    if (f) [f.last, f.rising, f.inRun] = [NaN, level === 0, false];
    else [this.#last, this.#rising, this.#inRun] = [NaN, level === 0, false];
  }

  #period(p: number): void {
    this.#count++;
    if (p < this.#min) this.#min = p;
    if (p > this.#max) this.#max = p;
    this.#sum += p;
    if (!this.#inRun) this.#runs++;
    this.#inRun = true;
    if (!this.#counts) return;
    const hot = this.#hot;
    if (this.#hit < this.#hotLength && hot[this.#hit] === p) {
      this.#hotCounts[this.#hit]++;
      return;
    }
    for (let k = 0; k < this.#hotLength; k++) {
      if (hot[k] === p) {
        this.#hotCounts[k]++;
        this.#hit = k;
        return;
      }
    }
    if (this.#hotLength < HOT) {
      hot[this.#hotLength] = p;
      this.#hotCounts[this.#hotLength] = 1;
      this.#hit = this.#hotLength++;
      return;
    }
    if (this.#held === this.#batch.length) this.#merge();
    this.#batch[this.#held++] = p;
  }

  /** The batch and the hot periods merged into the counts; a batch at least as long as the
   * counts after. */
  #merge(): void {
    if (!this.#counts) return;
    const n = this.#hotLength;
    const order = Array.from({ length: n }, (_, k) => k).sort((a, b) => this.#hot[a] - this.#hot[b]);
    const hot = { values: Float64Array.from(order, (k) => this.#hot[k]), counts: Float64Array.from(order, (k) => this.#hotCounts[k]), length: n };
    const all = merged(merged(this.#counts, hot), counted(this.#batch, this.#held));
    [this.#held, this.#hotLength, this.#hit] = [0, 0, 0];
    if (all.length > this.#distinctAtMost) {
      [this.#counts, this.#batch] = [null, new Float64Array(0)];
      return;
    }
    this.#counts = all;
    if (this.#batch.length < all.length) this.#batch = new Float64Array(2 ** Math.ceil(Math.log2(all.length)));
  }

  /** The sorted period at index `i`. */
  #at(i: number): number {
    const { values, counts, length } = this.#counts!;
    let k = 0;
    for (let seen = counts[0]; seen <= i && k + 1 < length; seen += counts[++k]);
    return values[k];
  }

  /**
   * Ends the first pass. The fences, where a second pass over the same edges is wanted: none
   * where the span has fewer than two rising edges, or past `distinctAtMost` distinct periods.
   */
  fences(): { lo: number; hi: number } | null {
    this.#merge();
    const n = this.#count;
    if (n === 0 || !this.#counts) return null;
    // Tukey's fences: Q1 = p[⌊(n − 1)/4⌋], Q3 = p[⌈3(n − 1)/4⌉], IQR at least one tick, the
    // source's.
    const q1 = this.#at(Math.floor((n - 1) / 4));
    const q3 = this.#at(Math.ceil((3 * (n - 1)) / 4));
    const iqr = Math.max(q3 - q1, 1);
    const [lo, hi] = [q1 - 1.5 * iqr, q3 + 1.5 * iqr];
    this.#fence = { lo, hi, rising: this.#level === 0, last: NaN, inRun: false, used: 0, runs: 0, span: 0 };
    return { lo, hi };
  }

  /** The second pass's next edge, after `fences`. */
  again(tick: number): void {
    const f = this.#fence!;
    if (f.rising) {
      if (!Number.isNaN(f.last)) {
        const p = tick - f.last;
        if (p >= f.lo && p <= f.hi) {
          f.used++;
          f.span += p;
          if (!f.inRun) f.runs++;
          f.inRun = true;
        } else f.inRun = false;
      }
      f.last = tick;
    }
    f.rising = !f.rising;
  }

  /** The figures, as `periodStats` gives them, once `fences` and any second pass are done. */
  stats(): PeriodStats | null {
    const count = this.#count;
    if (count === 0) return null;
    const [sourceMin, sourceMax] = [this.#min, this.#max];
    if (!this.#counts || !this.#fence) return { count, sourceMedian: null, sourceMin, sourceMax, used: count, runs: this.#runs, sourceSpan: this.#sum };
    const { used, runs, span } = this.#fence;
    return { count, sourceMedian: this.#at((count - 1) >> 1), sourceMin, sourceMax, used, runs, sourceSpan: span };
  }
}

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
export function periodStats({ level, ticks, gapEnds }: SourceEdges, distinctAtMost = DISTINCT_AT_MOST): PeriodStats | null {
  const counter = new PeriodCounter(level, distinctAtMost);
  feed(counter, ticks, gapEnds, (t) => counter.edge(t));
  if (counter.fences()) feed(counter, ticks, gapEnds, (t) => counter.again(t));
  return counter.stats();
}

/** The cycles of a span's edges, from rise to rise or from fall to fall; an edge at or past source
 * tick `past` only closes one. */
export function cyclesOf(edges: SourceEdges, from: CyclesAsk["from"], past: number): Cycles {
  // Counted from fall to fall, a channel is one the other way up.
  const turned = (level: 0 | 1) => (from === "fall" ? (1 - level) as 0 | 1 : level);
  const e = { ...edges, level: turned(edges.level), gapEnds: edges.gapEnds.map(([t, level]) => [t, turned(level)] as const) };
  const periods = periodStats(e);
  let starts = 0;
  let shortestAt: number | null = null;
  let longestAt: number | null = null;
  let last = NaN;
  let next = e.level === 0;
  const gap = (level: 0 | 1) => {
    last = NaN;
    next = level === 0;
  };
  feed({ gap }, e.ticks, e.gapEnds, (t) => {
    if (next) {
      if (t - last === periods?.sourceMin) shortestAt ??= last;
      if (t - last === periods?.sourceMax) longestAt ??= last;
      last = t;
      if (t < past) starts++;
    }
    next = !next;
  });
  return { starts, periods, shortestAt, longestAt };
}

/** `ticks` to `counter` through `pass`, each of `gapEnds` to its `gap` before the first edge past
 * it, and those after the last edge after it. */
function feed(counter: { gap(level: 0 | 1): void }, ticks: ArrayLike<number>, gapEnds: readonly GapEnd[], pass: (tick: number) => void): void {
  let next = 0;
  for (let i = 0; i < ticks.length; i++) {
    for (; next < gapEnds.length && gapEnds[next][0] <= ticks[i]; next++) counter.gap(gapEnds[next][1]);
    pass(ticks[i]);
  }
  for (; next < gapEnds.length; next++) counter.gap(gapEnds[next][1]);
}

/** The running clock's rate, with its digits, `m` the channel's source's. Null where its periods take no
 * time: a source can have two edges at one tick. */
export function formatClockRate(s: PeriodStats, timebase: Ratio, m: Ratio): string | null {
  return formatSourceRate(s.used, s.sourceSpan, timebase, s.runs, m);
}

/** The running clock's period, as `formatClockRate`. */
export function formatClockPeriod(s: PeriodStats, timebase: Ratio, m: Ratio): string | null {
  return formatSourceMeanPeriod(s.used, s.sourceSpan, timebase, s.runs, m);
}

/**
 * "mean of 31 of 32 periods", "mean of 7 periods" when it kept them all, "one of 7 periods", "one
 * period"; past `DISTINCT_AT_MOST` distinct periods, "mean of 3,000,000 periods: no median, and
 * pauses not set aside, past 2,097,152 distinct periods".
 */
export function clockNote(s: PeriodStats): string {
  const n = formatCount(s.count);
  if (s.sourceMedian === null) return trN(s.count, "mean of {n} periods: no median, and pauses not set aside, past {most} distinct periods", { n, most: formatCount(DISTINCT_AT_MOST) });
  if (s.used === 1) return s.count === 1 ? tr("one period") : trN(s.count, "one of {n} periods", { n });
  return s.used === s.count ? trN(s.count, "mean of {n} periods", { n }) : trN(s.count, "mean of {used} of {n} periods", { used: formatCount(s.used), n });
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
  if (!Number.isFinite(top) || !Number.isFinite(bottom)) throw new RangeError(`${top} or ${bottom} is not finite`);
  return figure<[string, string]>(() => {
    const units = prefixedUnits(unit);
    const [tn, td] = rational(top);
    const [bn, bd] = rational(bottom);
    const t = roundAt(tn, td, place);
    const b = roundAt(bn, bd, place);
    const abs = (x: bigint) => (x < 0n ? -x : x);
    const u = unitFor(abs(t) >= abs(b) ? t : b, place, units);
    return [formatScaled(t, place, units, u), formatScaled(b, place, units, u)];
  }, [PAST, PAST]);
}

/** A scale's marks in one line, their unit said once: "2.4 to 3.4 V". */
export function formatMarksLine(top: number, bottom: number, place: number, unit: string): string {
  const [t, b] = formatMarks(top, bottom, place, unit);
  return top === bottom || t === b ? t : tr("{first} to {second}", { first: b.split(NBSP)[0], second: t });
}

/** The widest a scale's mark in `unit` reads, which a names column keeps room for whatever range
 * the scale shows, so a zoom, a move or a fit of it leaves the plot where it is. */
export function widestMark(unit: string): string {
  return `${MINUS}888.888${NBSP}M${unit}`;
}

/** What a scale's marks say, as its accessible name reads them: "{bottom} to {top}", each as
 * `formatMarks` reads it, or the one value where the two meet. */
export function formatMarksSaid(top: number, bottom: number, place: number, unit: string): string {
  const [t, b] = formatMarks(top, bottom, place, unit);
  return top === bottom ? t : tr("{first} to {second}", { first: b, second: t });
}

/** 1, 2 or 5 times a power of ten, the smallest not below x, and that power's exponent. Null
 * unless x is finite and positive, where no step is the smallest. */
export function niceStep(x: number): { step: number; place: number } | null {
  if (!(Number.isFinite(x) && x > 0)) return null;
  let place = Math.floor(Math.log10(x));
  for (;;) {
    for (const m of [1, 2, 5]) {
      const step = Number(`${m}e${place}`);
      if (step >= x * (1 - 1e-12)) return { step, place };
    }
    place++;
  }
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
  const { ticks, m } = edges;
  if (what === "duration") {
    if (ticks.length < 2) return null;
    return { value: formatSourceInterval(ticks[ticks.length - 1] - ticks[0], timebase, m), note: tr("first edge to last") };
  }
  const stats = periodStats(edges);
  if (!stats) return { value: "\u2013", note: tr("no full period") };
  const value = what === "rate" ? formatClockRate(stats, timebase, m) : formatClockPeriod(stats, timebase, m);
  return { value: value ?? "\u2013", note: clockNote(stats) };
}

/** A download size: 4828 bytes is 4.7 KiB. */
export function formatBytes(n: number): string {
  const units = ["bytes", "KiB", "MiB", "GiB"];
  let v = n;
  let u = 0;
  while (v >= 1024 && u < units.length - 1) {
    v /= 1024;
    u++;
  }
  return u === 0 ? trN(n, "{n} bytes", { n }) : `${v < 10 ? v.toFixed(1) : Math.round(v)} ${units[u]}`;
}

// What the view measures at one point: a digital channel's pulse around a tick, with its width,
// period, frequency and duty, or where a pixel is too crowded for a pulse, its edges and its
// share of time high; and an analog channel's value or range at a pixel. The view shows it beside
// the pointer and in cursor A's readout line.

import { formatCount, formatPartInterval, formatSourceInterval, formatSourceRate, ONE } from "./readouts.ts";
import { counts, dutyShare } from "./render/shade.ts";
import { lowerBound } from "./search.ts";
import {
  channelSampleTick,
  channelStart,
  inChannel,
  mapOf,
  partPast,
  sampleAtOrBefore,
  sampleHolding,
  tickOf,
  type AnalogChannel,
  type AnalogOverview,
  type DigitalChannel,
  type DigitalOverview,
  type Edges,
  type Ratio,
  type Samples,
  type Source,
  type Tick,
} from "./source.ts";

/** The ticks where a channel's level is known, `start..end`. An edge can lie at the channel's own
 * start (FORMAT.md, "Blocks"). */
export interface Known {
  readonly start: Tick;
  readonly end: Tick;
}

/** The span of digital channel `c`'s data around `tick`, between the gaps either side; the whole of
 * it without a tick, or where no span holds it. At a gap it ends at the first source tick of
 * the gap's first axis tick: an edge before the gap can share that axis tick, and none is shown
 * there. */
export function knownSpan(c: DigitalChannel, tick?: number): Known {
  const map = mapOf(c);
  let start = tickOf(map, channelStart(c), c.sourceTicks?.[0]);
  const end = tickOf(map, c.end, c.sourceTicks?.[1]);
  const whole = { start, end };
  const shares = map.m.num < map.m.den;
  if (tick === undefined || tick < start.axis || tick >= end.axis) return whole;
  for (const g of c.gaps ?? []) {
    if (tick < g.from) return { start, end: tickOf(map, g.from, shares ? undefined : g.sourceTicks?.[0]) };
    if (tick < g.to) return whole;
    start = tickOf(map, g.to, g.sourceTicks?.[1]);
  }
  return { start, end };
}

/** Edge `k` of `e`, channel `c`'s. */
const edgeTick = (c: DigitalChannel, e: Edges, k: number): Tick => tickOf(mapOf(c), e.ticks[k], e.sourceTicks?.[k]);

/**
 * An edge's place: a tick, `null` where there is none (the pulse runs from where the channel's level
 * is first known, or to its end), or `undefined` where the data in hand does not reach it.
 */
export type EdgeAt = Tick | null | undefined;

/** The pulse a tick lies in: the level over it and the edges around it. */
export interface Pulse {
  readonly level: 0 | 1;
  /** The edge the pulse starts at. */
  readonly start: EdgeAt;
  /** The edge it ends at. */
  readonly end: EdgeAt;
  /** The edge after `end`, which closes the period that starts at `start`. */
  readonly next: EdgeAt;
}

/**
 * The pulse at `tick` from channel `c`'s edges read over [from, to), which hold `tick`. An edge at a
 * tick is where the new level starts.
 */
export function pulseFromEdges(e: Edges, c: DigitalChannel, from: number, to: number, known: Known, tick: number): Pulse {
  const t = e.ticks;
  // The edges at or before the tick.
  const i = lowerBound(t, tick + 1);
  const level = ((e.level ^ (i & 1)) & 1) as 0 | 1;
  const start: EdgeAt = i > 0 ? edgeTick(c, e, i - 1) : from <= known.start.axis ? null : undefined;
  const after = (k: number): EdgeAt => (k < t.length ? edgeTick(c, e, k) : to >= known.end.axis ? null : undefined);
  const end = after(i);
  return { level, start, end, next: end === null ? null : after(i + 1) };
}

/** Whether every edge the pulse's figures need is in hand. */
export function complete(p: Pulse): boolean {
  return p.start !== undefined && p.end !== undefined && p.next !== undefined;
}

/** Below this many ticks, a search reads the span's edges rather than narrowing further. */
const DIRECT = 1 << 16;
/** A search narrows by about this many buckets a step. */
const FAN = 64;

/**
 * The first edge in [lo, hi) (`dir` 1) or the last (`dir` -1) of `c`, channel `channel` of `source`,
 * or null where there is none. It reads the overview's densities to narrow the span, a level at a
 * time, and the edges of one small span at the end, so finding the edges of a long quiet stretch
 * downloads little.
 */
export async function findEdge(source: Source, channel: number, c: DigitalChannel, lo: number, hi: number, dir: 1 | -1, signal?: AbortSignal): Promise<Tick | null> {
  if (hi <= lo) return null;
  const direct = async () => {
    const e = await source.edges(channel, lo, hi, signal);
    const t = e.ticks;
    const k = dir > 0 ? lowerBound(t, lo) : lowerBound(t, hi) - 1;
    return k >= 0 && k < t.length && t[k] >= lo && t[k] < hi ? edgeTick(c, e, k) : null;
  };
  if (hi - lo <= DIRECT) return direct();
  const ov = await source.overview(channel, lo, hi, Math.ceil((hi - lo) / FAN), signal);
  if (!ov || ov.kind !== "digital" || ov.bucket >= hi - lo) return direct();
  const n = ov.density.length;
  for (let j = 0; j < n; j++) {
    const k = dir > 0 ? j : n - 1 - j;
    if (ov.density[k] === 0) continue;
    const s = Math.max(lo, ov.start + k * ov.bucket);
    const e = Math.min(hi, ov.start + (k + 1) * ov.bucket);
    if (e <= s) continue;
    // A bucket at the span's end can hold its edge outside the span: then the next one has it.
    const found = await findEdge(source, channel, c, s, e, dir, signal);
    if (found !== null) return found;
  }
  return null;
}

/** Fills in the edges `p` lacks, searching the source, of which `c` is channel `channel`. */
export async function completePulse(source: Source, channel: number, c: DigitalChannel, p: Pulse, tick: number, known: Known, signal?: AbortSignal): Promise<Pulse> {
  const find = (lo: number, hi: number, dir: 1 | -1) => findEdge(source, channel, c, lo, hi, dir, signal);
  const start = p.start !== undefined ? p.start : await find(known.start.axis, tick + 1, -1);
  const end = p.end !== undefined ? p.end : await find(tick + 1, known.end.axis, 1);
  let next = p.next;
  if (next === undefined && end !== null) {
    // A pulse the source stamped with one time, or a tick long where two of its ticks share one:
    // the period's last edge shares the tick of `end`.
    const at = await source.edges(channel, end.axis, end.axis + 1, signal);
    next = at.ticks.length > 1 ? edgeTick(c, at, 1) : await find(end.axis + 1, known.end.axis, 1);
  } else if (next === undefined) next = null;
  return { level: p.level, start, end, next };
}

/** A pulse's figures, as text: what a label or a readout line shows. */
export interface PulseFigures {
  readonly level: "high" | "low";
  /** The pulse's width; "at least ..." where it runs from the capture's start or to its end. */
  readonly width: string;
  /** The width's reciprocal as a rate, where both edges are known: one UART bit gives the baud rate. */
  readonly inverseWidth: string | null;
  readonly period: string | null;
  readonly frequency: string | null;
  /** The share of the period spent high. */
  readonly duty: string | null;
}

/**
 * A complete pulse's figures, from its edges' source ticks. Widths are whole ones; a rate and a duty
 * carry the digits they support. `m` is how many of the recording's ticks one of the source's lasts.
 */
export function pulseFigures(p: Pulse, timebase: Ratio, known: Known, m: Ratio): PulseFigures {
  const level = p.level ? "high" : "low";
  const [s, e, n] = [p.start, p.end, p.next].map((t) => t?.source ?? null);
  const interval = (ticks: number) => formatSourceInterval(ticks, timebase, m);
  let width: string;
  if (s !== null && e !== null) width = interval(e - s);
  // A channel known from the capture's start spans it; one moved or trimmed spans what it records.
  else if (s === null && e === null) width = `${known.start.axis === 0 ? "the whole capture" : "all it records"}, ${interval(known.end.source - known.start.source)}`;
  else width = `at least ${interval(e === null ? known.end.source - s! : e - known.start.source)}`;
  const inverseWidth = s !== null && e !== null ? formatSourceRate(1, e - s, timebase, 1, m) : null;
  if (s === null || e === null || n === null) return { level, width, inverseWidth, period: null, frequency: null, duty: null };
  const period = n - s;
  const high = p.level ? e - s : n - e;
  return {
    level,
    width,
    inverseWidth,
    period: interval(period),
    frequency: formatSourceRate(1, period, timebase, 1, m),
    duty: formatDuty(high, period),
  };
}

/**
 * `high` of `period` ticks of the source, as a percentage. Each span is off by less than one of
 * them, so the share is uncertain by about 100 / period percent; the last digit shown is at the
 * largest power of ten not larger than that, as a rate's is.
 */
export function formatDuty(high: number, period: number): string {
  return formatShare((100 * high) / period, Math.floor(Math.log10(100 / period)));
}

/** `share`, a percentage, with its last digit at 10^`place`. */
function formatShare(share: number, place: number): string {
  // A no-break space before the unit, as every readout writes it.
  if (place < 0) return `${share.toFixed(-place)}\u00a0%`;
  return `${Math.round(share / 10 ** place) * 10 ** place}\u00a0%`;
}

/** An analog channel at one pixel of the plot. */
export type AnalogAt =
  | { readonly kind: "value"; readonly value: number }
  | { readonly kind: "range"; readonly min: number; readonly max: number }
  | { readonly kind: "none" };

/**
 * An analog channel over the ticks [t0, t1) a pixel covers, from samples read over the span: the
 * one sample whose time holds `tick` where the pixel holds at most one, else the smallest and
 * largest whose time meets it, as the trace draws them.
 */
export function analogFromSamples(c: AnalogChannel, s: Samples, t0: number, t1: number, tick: number): AnalogAt {
  const from = Math.max(channelStart(c), Math.ceil(t0));
  const before = sampleAtOrBefore(c, from);
  if (before === null || !inChannel(c, Math.floor(tick))) return { kind: "none" };
  // A sample before a loss or a pause that `t0` lies in ended there.
  const first = sampleHolding(c, from) ?? before + 1;
  let last = first;
  while (last + 1 < c.count && channelSampleTick(c, last + 1) < t1) last++;
  const value = (i: number) => (i >= s.first && i < s.first + s.values.length ? s.values[i - s.first] : NaN);
  if (last <= first || channelSampleTick(c, first + 1) >= t1) {
    const at = sampleHolding(c, Math.floor(tick));
    const v = at === null ? NaN : value(at);
    return Number.isFinite(v) ? { kind: "value", value: v } : { kind: "none" };
  }
  let min = Infinity;
  let max = -Infinity;
  for (let i = first; i <= last; i++) {
    const v = value(i);
    if (!Number.isFinite(v)) continue;
    if (v < min) min = v;
    if (v > max) max = v;
  }
  return min <= max ? (min === max ? { kind: "value", value: min } : { kind: "range", min, max }) : { kind: "none" };
}

/** An analog channel over [t0, t1) from an overview: the smallest and largest of the buckets it meets. */
export function analogFromOverview(o: AnalogOverview, t0: number, t1: number): AnalogAt {
  const k0 = Math.max(0, Math.floor((t0 - o.start) / o.bucket));
  const k1 = Math.min(o.min.length, Math.ceil((t1 - o.start) / o.bucket));
  let min = Infinity;
  let max = -Infinity;
  for (let k = k0; k < k1; k++) {
    if (o.min[k] < min) min = o.min[k];
    if (o.max[k] > max) max = o.max[k];
  }
  return min <= max ? (min === max ? { kind: "value", value: min } : { kind: "range", min, max }) : { kind: "none" };
}

/**
 * A pixel too crowded to measure a pulse in: how many edges, over how many ticks, and its known
 * time's share high. From edges each is exact; from an overview each is the bounds its buckets'
 * densities and duties give (FORMAT.md, "Overview"), over the buckets the pixel meets, whole. Its
 * ticks are the axis's, as the pixel is, and a part of one where an edge or an end of the channel's
 * data lies between two of them.
 */
export interface Dense {
  /** The least and the most edges, equal where exact. */
  readonly edges: readonly [number, number];
  /** The ticks the figures cover. */
  readonly ticks: number;
  /** From edges: its ticks high, of those known. */
  readonly exact?: { readonly high: number; readonly known: number };
  /** From an overview: the least and the most share of its time high, 0 to 1, where the channel is
   * known throughout it. */
  readonly share?: readonly [number, number];
}

/** Ticks `[t0, t1)` from channel `c`'s edges whose level at their span's start is `e.level`, within
 * `known`, each edge at its own time, its source's, not the axis tick it maps to. */
export function denseFromEdges(e: Edges, c: DigitalChannel, t0: number, t1: number, known: Known): Dense {
  const [from, to] = [Math.ceil(t0), Math.ceil(t1)];
  const a = Math.max(from, known.start.axis);
  const b = Math.max(a, Math.min(to, known.end.axis));
  const t = e.ticks;
  const i = lowerBound(t, a);
  const j = lowerBound(t, b, i);
  const map = mapOf(c);
  const { den } = map.m;
  // Times in whole ticks, and in parts of one past them (`partPast`). The pixel's own ends are
  // whole; the channel's, where the pixel reaches past them, needn't be.
  const bound = (tick: Tick, cuts: boolean) => (cuts && a < b ? partPast(map, tick.source) : 0);
  const start = bound(known.start, a === known.start.axis);
  const end = bound(known.end, to > b && b === known.end.axis);
  let level = (e.level ^ (i & 1)) & 1;
  let [at, atPart, high, highParts] = [a, start, 0, 0];
  for (let k = i; k < j; k++) {
    const part = den === 1 ? 0 : partPast(map, edgeTick(c, e, k).source);
    if (level) [high, highParts] = [high + t[k] - at, highParts + part - atPart];
    [at, atPart] = [t[k], part];
    level ^= 1;
  }
  if (level) [high, highParts] = [high + b - at, highParts + end - atPart];
  const ticks = b - a + (end - start) / den;
  return { edges: [j - i, j - i], ticks, exact: { high: high + highParts / den, known: ticks } };
}

/** Ticks `[t0, t1)` from an overview: the buckets they meet, whole, held to the recording's
 * `length`. A bucket outside the channel's kept span adds its edges and none of its time. No share
 * where the ticks or their buckets reach out of `known`: a duty counts a gap, and the time past the
 * channel's end, at the level from before (FORMAT.md, "Overview").
 *
 * A duty has each edge at the axis tick it maps to. Where a tick of the channel's source isn't whole
 * on the axis, `m` of its ticks, the edge itself lies up to a tick later: the share's bounds are as
 * much wider. */
export function denseFromOverview(o: DigitalOverview, t0: number, t1: number, known: Known, length: number, m: Ratio): Dense {
  const k0 = Math.max(0, Math.floor((t0 - o.start) / o.bucket));
  const k1 = Math.min(o.density.length, Math.max(k0 + 1, Math.ceil((t1 - o.start) / o.bucket)));
  let [lo, hi] = [0n, 0n];
  let [ticks, least, most] = [0, 0, 0];
  for (let k = k0; k < k1; k++) {
    const [few, many] = counts(o.density[k]) ?? [0n, 0n];
    [lo, hi] = [lo + few, hi + many];
    const b0 = o.start + k * o.bucket;
    const held = Math.max(0, Math.min(b0 + o.bucket, length) - b0);
    // A bucket past the duties reads as outside the kept span, as the columns read it.
    const s = dutyShare(o.duty[k] ?? 15);
    if (!s) continue;
    // A tick at most for each fall, which adds time high, and for each rise, which takes it.
    const late = m.den === 1 ? 0 : Number((many + 1n) / 2n);
    ticks += held;
    least += Math.max(0, held * s[1] - late);
    most += Math.min(held, held * s[2] + late);
  }
  const start = o.start + k0 * o.bucket;
  const end = Math.max(start, Math.min(o.start + k1 * o.bucket, length));
  const from = Math.min(start, Math.max(0, Math.floor(t0)));
  const to = Math.max(end, Math.min(Math.ceil(t1), length));
  const whole = known.start.axis <= from && to <= known.end.axis;
  return {
    edges: [Number(lo), Number(hi)],
    ticks: end - start,
    // From none to all of it says nothing.
    ...(whole && (least > 0 || most < ticks) && { share: [least / ticks, most / ticks] as const }),
  };
}

/** A share from 0 to 1 as a percentage to a tenth: the bounds a duty gives are 1/28 apart. */
export const percent = (x: number) => `${(100 * x).toFixed(1)} %`;

/** A crowded pixel's figures as the label's lines: its edges over its time, then its share of
 * that time high, where it has one. `step` as `pulseFigures` takes it, for the time, and for an
 * exact share, which reads as a duty over that time does, but to no more than a tenth: finer would
 * only crowd the label. */
export function denseFigures(d: Dense, timebase: Ratio, step: Ratio = ONE): string[] {
  const [lo, hi] = d.edges;
  const count = lo === hi ? formatCount(lo) : `${formatCount(lo)} to ${formatCount(hi)}`;
  const lines = [`${count} edge${hi === 1 ? "" : "s"} in ${formatPartInterval(d.ticks, timebase, step)}`];
  if (d.exact && d.exact.known > 0) {
    const { high, known } = d.exact;
    const place = Math.floor(Math.log10(100 / ((known * step.den) / step.num)));
    lines.push(`high ${formatShare((100 * high) / known, Math.max(place, -1))}`);
  } else if (d.share) {
    const [least, most] = d.share;
    if (least === most) lines.push(`high ${percent(least)}`);
    else if (least <= 0) lines.push(`high under ${percent(most)}`);
    else if (most >= 1) lines.push(`high over ${percent(least)}`);
    else lines.push(`high ${(100 * least).toFixed(1)} to ${percent(most)}`);
  }
  return lines;
}

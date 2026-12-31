// What a view's channels do between its cursors, or at the one there is, read from the recording:
// each digital channel's edges and cycles or the pulse a cursor lies in, each analog channel's
// value at a cursor and its statistics, and where on the plot the figures of them are.

import { countEdges, type Cycles, type CyclesAsk, type PeriodStats } from "../readouts.ts";
import { completePulse, knownSpan, pulseFigures, pulseFromEdges, type PulseFigures } from "../probe.ts";
import type { Track } from "../render/track.ts";
import { axisTick, channelM, channelSampleTick, channelStart, cyclesIn, gapsMeeting, inChannel, mapOf, sampleHolding, spanned, type AnalogChannel, type DigitalChannel, type Ratio, type RecordingInfo, type SpanStatistics } from "../source.ts";
import type { Loaded } from "./base.ts";

/** What of a loaded recording is read here. */
export type Read = Pick<Loaded, "info" | "source">;

/** Ticks [start, end) of the recording. */
export interface Span {
  readonly start: number;
  readonly end: number;
}

/** The most samples read for the analog channels measured, all of them together: a channel whose
 * overview keeps no sums needs every sample of the span. */
export const SAMPLES_AT_MOST = 4_000_000;

/** Digital channel `index` with its gaps in a span: those its info states, or for a channel whose
 * gaps are in pages, those an answer over the span carries: an overview's, which brings no edge, or
 * where the source gives none, its edges'. */
async function withGaps(l: Read, index: number, { start, end }: Span): Promise<DigitalChannel> {
  const c = l.info.channels[index] as DigitalChannel;
  if (!c.paged) return c;
  const listed = (await l.source.overview(index, start, end, Number.MAX_SAFE_INTEGER))?.listed ?? (await l.source.edges(index, start, end)).listed;
  return spanned(c, listed) as DigitalChannel;
}

/** Whether channel `index` keeps what it has at `tick`, as a view that shapes trims it. */
export async function keeps(l: Read, index: number, tick: number): Promise<boolean> {
  const kept = await l.source.kept?.(index);
  return !kept || (tick >= kept.from && tick < kept.to);
}

/** What of a span channel `index` keeps, and up to where an edge ends a period in it: the one on the
 * span's end does, though it is none of its edges, but not one on the cut, which is cut. */
async function left(l: Read, index: number, { start, end }: Span): Promise<Span & { readonly closing: number }> {
  const kept = await l.source.kept?.(index);
  if (!kept) return { start, end, closing: end + 1 };
  const from = Math.max(start, kept.from);
  const to = Math.max(from, Math.min(end, kept.to));
  return { start: from, end: to, closing: Math.max(to, Math.min(end + 1, kept.to)) };
}

/** The value of analog channel `index` a cursor at `tick` reads: the sample's whose time holds it,
 * the last where several share a tick; null where none does, or what it has there is cut. */
export async function valueAt(l: Read, index: number, tick: number): Promise<number | null> {
  if (!(await keeps(l, index, tick))) return null;
  const c = l.info.channels[index];
  // A channel whose breaks are in pages is placed by those an answer at the tick carries.
  const cc = c.kind === "analog" && c.paged ? spanned(c, (await l.source.samples(index, tick, tick + 1)).listed) : c;
  if (cc.kind !== "analog") return null;
  const i = sampleHolding(cc, tick);
  if (i === null) return null;
  const from = channelSampleTick(cc, i);
  const s = await l.source.samples(index, from, from + 1);
  return s.values[i - s.first] ?? null;
}

/** The pulse of digital channel `index` that `tick` lies in, as the label at the pointer gives it;
 * null where the channel records nothing there, or what it has there is cut. Its figures are had
 * by calling what comes, in the words of whoever asks then. */
export async function pulseAt(l: Read, index: number, tick: number): Promise<(() => PulseFigures) | null> {
  if (!(await keeps(l, index, tick))) return null;
  const c = l.info.channels[index];
  if (c.kind !== "digital" || (!c.paged && !inChannel(c, tick))) return null;
  const e = await l.source.edges(index, tick, tick + 1);
  // A channel whose gaps are in pages knows them around the tick from the answer.
  const cc = spanned(c, e.listed);
  if (cc.kind !== "digital" || !inChannel(cc, tick)) return null;
  const known = knownSpan(cc, tick);
  const pulse = await completePulse(l.source, index, cc, pulseFromEdges(e, cc, tick, tick + 1, known, tick), tick, known);
  return () => pulseFigures(pulse, l.info.timebase, known, channelM(cc));
}

/** What a digital channel does over a span. */
export interface Between {
  readonly edges: number;
  readonly gaps: number;
  /** The level it stays at, where it has no edge and is known all through. */
  readonly stays: 0 | 1 | null;
  readonly cycles: Cycles;
}

/** The edges of digital channel `index` over what it keeps of a span, counted from the source's
 * index where it keeps one. */
export async function edgesIn(l: Read, index: number, span: Span): Promise<number> {
  const { start, end } = await left(l, index, span);
  return (await l.source.edgeCount?.(index, start, end)) ?? countEdges((await l.source.edges(index, start, end)).ticks, start, end);
}

/** Its cycles there. */
export async function cyclesOver(l: Read, index: number, span: Span, from: CyclesAsk["from"]): Promise<Cycles> {
  return cyclesIn(l.source, index, l.info.channels[index], { from, ...(await left(l, index, span)) });
}

/** What digital channel `index` does over what it keeps of a span; null where that is nothing. */
export async function between(l: Read, index: number, span: Span, from: CyclesAsk["from"]): Promise<Between | null> {
  const { start, end } = await left(l, index, span);
  const [c, edges, cycles] = await Promise.all([withGaps(l, index, { start, end }), edgesIn(l, index, span), cyclesOver(l, index, span, from)]);
  const known = { start: Math.max(start, channelStart(c)), end: Math.min(end, c.end) };
  if (known.start >= known.end) return null;
  const gaps = gapsMeeting(c.gaps, start, end);
  const still = edges === 0 && gaps === 0 && known.start === span.start && known.end === span.end;
  return { edges, gaps, cycles, stays: still ? (await l.source.edges(index, start, start + 1)).level : null };
}

/** Where the first of the shortest or of the longest periods in `cycles` of channel `c` is. */
export function periodPlace(c: DigitalChannel, cycles: Cycles, which: "shortest" | "longest"): Span | null {
  const at = which === "shortest" ? cycles.shortestAt : cycles.longestAt;
  if (at === null || !cycles.periods) return null;
  const lasts = which === "shortest" ? cycles.periods.sourceMin : cycles.periods.sourceMax;
  return { start: axisTick(mapOf(c), at), end: axisTick(mapOf(c), at + lasts) };
}

/** How many samples are read at once to find one among them, and how many parts a longer span is
 * looked over in. */
const FEW = 2 ** 16;
const PARTS = 256;

/** The tick of the first sample of analog channel `index` over a span that reads `value`, its
 * statistics' `min` or `max` there; null where none is found. The overview tells which parts of the
 * span may hold it, so only a few of its samples are read. */
export async function samplePlace(l: Read, index: number, span: Span, value: number): Promise<number | null> {
  const c = l.info.channels[index];
  if (c.kind !== "analog") return null;
  const { start, end } = await left(l, index, span);
  // The sample whose time only reaches into the span counts in its statistics.
  const at = c.paged ? spanned(c, (await l.source.samples(index, start, start + 1)).listed) : c;
  const first = at.kind === "analog" ? sampleHolding(at, start) : null;
  return find(l, index, c, first === null ? start : Math.min(start, channelSampleTick(at as AnalogChannel, first)), end, value);
}

async function find(l: Read, index: number, c: AnalogChannel, from: number, to: number, value: number): Promise<number | null> {
  const parts = ((to - from) * c.period.den) / c.period.num > FEW ? await l.source.overview(index, from, to, Math.ceil((to - from) / PARTS)) : null;
  if (parts?.kind !== "analog" || parts.bucket >= to - from) {
    const s = await l.source.samples(index, from, to);
    const cc = spanned(c, s.listed) as AnalogChannel;
    for (let k = s.values.indexOf(value); k >= 0; k = s.values.indexOf(value, k + 1)) {
      const tick = channelSampleTick(cc, s.first + k);
      if (tick >= from && tick < to) return tick;
    }
    return null;
  }
  for (let k = 0; k < parts.min.length; k++) {
    if (!(parts.min[k] <= value && value <= parts.max[k])) continue;
    const [a, b] = [Math.max(from, parts.start + k * parts.bucket), Math.min(to, parts.start + (k + 1) * parts.bucket)];
    // A part over the span's end may hold the value past it: the next one has it then.
    const found = b > a ? await find(l, index, c, a, b, value) : null;
    if (found !== null) return found;
  }
  return null;
}

/** Period figures as `tickwave-select` gives them: their times in the recording's ticks, `m` to
 * each of the source's, which need not be whole. */
export function selectedPeriods(stats: PeriodStats, m: Ratio) {
  const { count, sourceMedian, sourceMin, sourceMax, used, runs, sourceSpan } = stats;
  const ticks = (own: number) => (own * m.num) / m.den;
  return { count, median: sourceMedian === null ? null : ticks(sourceMedian), min: ticks(sourceMin), max: ticks(sourceMax), used, runs, span: ticks(sourceSpan) };
}

/** A span's analog channels being measured, or measured. */
export interface Measured {
  readonly info: RecordingInfo;
  /** The span and the channels, in words, to tell it from another. */
  readonly of: string;
  /** The most samples read for each. */
  readonly atMost: number;
  /** Each channel's, by its index. */
  readonly figures: ReadonlyMap<number, Promise<SpanStatistics>>;
  /** Them all, by channel name; null where the span went first, or a read failed. */
  readonly all: Promise<Record<string, SpanStatistics> | null>;
  readonly stop: AbortController;
}

/** The analog channels' statistics over one span at a time. */
export class Measuring {
  #measured: Measured | null = null;

  /** The statistics of `analog`, each channel's as it comes, over `span`: read once for as long as
   * it stays the span, whatever else is asked for. The reads for the one before stop, so a span
   * dragged to and fro has one span's reads under way. */
  of(l: Read, { start, end }: Span, analog: readonly Track[]): Measured {
    const of = [start, end, ...analog.map((t) => t.index)].join(" ");
    if (this.#measured?.info === l.info && this.#measured.of === of) return this.#measured;
    this.stop();
    const stop = new AbortController();
    const atMost = Math.floor(SAMPLES_AT_MOST / Math.max(1, analog.length));
    const reads = analog.map((t) => l.source.statistics!(t.index, start, end, atMost, stop.signal));
    const all = Promise.all(reads).then(
      (s) => Object.fromEntries(analog.map((t, i) => [t.channel.name, s[i]])),
      () => {
        // Asked for again, it is read again.
        if (this.#measured === measured) this.#measured = null;
        return null;
      },
    );
    const measured: Measured = { info: l.info, of, atMost, figures: new Map(analog.map((t, i) => [t.index, reads[i]])), all, stop };
    return (this.#measured = measured);
  }

  stop(): void {
    this.#measured?.stop.abort();
    this.#measured = null;
  }
}

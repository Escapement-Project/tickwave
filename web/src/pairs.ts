// The pairs of two digital channels' edges, from each edge of one kind to the next of another, as the
// recording's module reads them (crates/view/src/pairs.rs), and how a readout writes them.

import { formatInterval, formatSourceInterval } from "./readouts.ts";
import type { Span } from "./shape-rules.ts";
import type { Ratio } from "./source.ts";
import { ticksAround, type TimeSpec } from "./time.ts";

/** Which of a digital channel's edges: its rises, its falls, or either. */
export type EdgeKind = "rise" | "fall" | "edge";

export const EDGE_KINDS: readonly EdgeKind[] = ["rise", "fall", "edge"];

/** One end of a pair: which edges of which channel, by its index. */
export interface PairEnd {
  readonly channel: number;
  readonly kind: EdgeKind;
}

/** What a view that shapes does to a channel, by its index: its move, and the ticks it keeps. */
export interface ChannelShape {
  readonly channel: number;
  readonly by: number;
  readonly keep: readonly [number, number] | null;
}

export interface PairsAsk {
  /** From each of the first's edges to the next of the second's. */
  readonly ends: readonly [PairEnd, PairEnd];
  /** Both edges of a pair lie in ticks [start, end). */
  readonly start: number;
  readonly end: number;
  readonly shape: readonly ChannelShape[];
  /** `PairsRead.first` holds only those that last from the one to less than the other, in their
   * unit's ticks. */
  readonly lasting?: readonly [number, number];
  /** Which of them it holds: the first in time, where this is left out, or the longest or the shortest. */
  readonly by?: PairOrder;
}

export type PairOrder = "time" | "longest" | "shortest";

/** What an analog channel comes to, its charge or whatever its values add up to over time, over many
 * stretches. */
export interface TotalsAsk {
  readonly channel: number;
  /** Two ticks each, or each pair of edges that this asks for. */
  readonly over: Float64Array | PairsAsk;
  /** The most samples it reads for one of them. */
  readonly atMost: number;
  /** Where it is trimmed, the channel's own ticks that a pair is measured over. */
  readonly kept?: Span;
}

/** The same as far as it is worked out. */
export interface TotalsRead {
  readonly done: boolean;
  /** How much of them that is, from 0 to 1. */
  readonly part: number;
  /** All together: null where none holds a sample that counts, and not finite where one of them takes
   * too many. */
  readonly sum: number | null;
  /** Of pairs, once all are read, those with the most, the most first, and those with the least: three
   * numbers each, as `PairsRead.first`. */
  readonly most: Float64Array;
  readonly least: Float64Array;
}

export interface TotalsReading {
  /** Goes on for one turn. */
  on(signal?: AbortSignal): Promise<TotalsRead>;
  close(): void;
}

/** The sides of a limit, and what each is called. */
export const SIDES = ["under", "over"] as const;
export type Side = (typeof SIDES)[number];

/** From how many ticks to less than how many a pair on `side` of a limit lasts, the limit as `pairLimit`
 * gives it: one at the limit is on neither. */
export function ticksPast(side: Side, [floor, ceil]: readonly [number, number]): readonly [least: number, end: number] {
  return side === "under" ? [0, ceil] : [floor + 1, Infinity];
}

/** Edges in no pair: how many, and the first of them, by their ticks. */
export interface LeftOut {
  readonly count: number;
  readonly first: Float64Array;
}

/** How many pairs are under a limit and over it, and how many of `wider`'s are under it. */
export interface PairsPast {
  readonly under: number;
  readonly over: number;
  readonly wider: number | null;
}

/** Pairs as far as they are read. A pair is three numbers: its edges' ticks, and the time between
 * them in `unit`. */
export interface PairsRead {
  readonly done: boolean;
  /** How much of them that is, by the edges read, from 0 to 1. */
  readonly part: number;
  readonly count: number;
  /** Null where there is no pair, or too many different times to keep. */
  readonly median: number | null;
  /** Times are in ticks of the source both channels are of, each `num / den` of the recording's;
   * or where not `own`, between two sources, in the recording's, read to `num / den` of them. */
  readonly unit: { readonly own: boolean; readonly num: number; readonly den: number };
  /** The shortest pairs, shortest first, and the longest, longest first. */
  readonly shortest: Float64Array;
  readonly longest: Float64Array;
  /** The first of them in order of time. */
  readonly first: Float64Array;
  /** The first kind's edges with no second one before the next of them, and the second kind's with
   * no first one since the last pair. */
  readonly alone: readonly [LeftOut, LeftOut];
  /** Edges whose partner may be where a channel isn't known, or outside the span. */
  readonly unsure: LeftOut;
  /** The pairs with both edges of one end's channel, 0 the first, where those are more. */
  readonly wider: { readonly end: 0 | 1; readonly count: number; readonly shortest: Float64Array } | null;
}

/** Pairs being read: `on` reads further and gives what is read so far, until that is `done`. Given
 * up by its signal, it goes on from there when called again. */
export interface PairsReading {
  on(signal?: AbortSignal): Promise<PairsRead>;
  /** What a limit between two whole ticks of their unit, or on one, parts those last given into;
   * null where they have too many different times to tell. */
  past(floor: number, ceil: number): Promise<PairsPast | null>;
  /** How many of them are shorter than each of `times`, ticks of their unit; null as `past` is. */
  under(times: Float64Array): Promise<Float64Array | null>;
  close(): void;
}

/** A time between a pair's edges, to the digit its source's tick gives. */
export function formatPair(ticks: number, { own, num, den }: PairsRead["unit"], timebase: Ratio): string {
  const m = { num, den };
  return own ? formatSourceInterval(ticks, timebase, m) : formatInterval(ticks, timebase, m);
}

/** `limit` as `PairsReading.past` takes it. */
export function pairLimit(limit: TimeSpec, { own, num, den }: PairsRead["unit"], timebase: Ratio): [number, number] {
  return ticksAround(limit, timebase, own ? { num, den } : { num: 1, den: 1 });
}

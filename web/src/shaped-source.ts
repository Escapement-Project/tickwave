// A recording with each channel moved along the time axis by its own offset, in whole ticks: the
// convert flow's preview of a move, drawn from the recording already converted. Times are the
// capture's own, so a channel moved before the capture's start reaches below tick 0, and nothing
// else moves with it. Nothing is resampled: every edge and sample keeps its tick, plus the offset. A
// channel whose clock runs apart from a merge's others can be stretched as well, as the merge would.

import type { Cycles, CyclesAsk } from "./readouts.ts";
import type { TotalsAsk, TotalsReading } from "./pairs.ts";
import type { Grid } from "./render/columns.ts";
import type { Pulse, PulseAsk } from "./render/lengths.ts";
import { cyclesIn, listedOnAxis, mapOf, placed, placedTrace, product, spansBy, type Channel, type Crossing, type CrossingTrace, type Edges, type Level, type Overview, type RecordingInfo, type Rests, type Samples, type Source, type SpanStatistics, type Swings, type Thresholds } from "./source.ts";
import { ALIKE, placeOf, tickAt, type Lie } from "./two-clocks.ts";

export class ShapedSource implements Source {
  readonly #inner: Source;
  readonly #base: RecordingInfo;
  #lies: Lie[];
  #info: RecordingInfo;

  constructor(inner: Source, info: RecordingInfo) {
    this.#inner = inner;
    this.#base = info;
    this.#lies = info.channels.map(() => UNMOVED);
    this.#info = info;
  }

  /** The recording as converted, which this one moves. */
  get inner(): Source {
    return this.#inner;
  }

  /** Each channel's offset in ticks, in channel order. */
  get offsets(): readonly number[] {
    return this.#lies.map((l) => l.align);
  }

  /** Moves channel `channel` to `ticks` from where the capture has it. */
  setOffset(channel: number, ticks: number): void {
    this.lay(channel, { ...this.#lies[channel], align: ticks });
  }

  /** Where channel `channel` lies: its offset, and its stretch. */
  lie(channel: number): Lie {
    return this.#lies[channel] ?? UNMOVED;
  }

  /** Has channel `channel` lie at `lie` from where the capture has it. */
  lay(channel: number, lie: Lie): void {
    if (!Number.isSafeInteger(lie.align)) throw new RangeError(`an offset is a whole number of ticks, not ${lie.align}`);
    this.#lies = this.#lies.map((l, i) => (i === channel ? lie : l));
    this.#info = shaped(this.#base, this.#lies);
  }

  #placing(channel: number): Placing {
    return placing(this.#base.channels[channel], this.#lies[channel]);
  }

  /** The recording as moved: each channel's data where its offset puts it, and the length to the
   * end of the last. */
  get shapedInfo(): RecordingInfo {
    return this.#info;
  }

  info(): Promise<RecordingInfo> {
    return Promise.resolve(this.#info);
  }

  prefetch(): Promise<void> {
    return this.#inner.prefetch();
  }

  /** `[start, end)` in the capture's ticks, kept to where the channel's data can be. */
  #span(channel: number, start: number, end: number): [number, number, Placing] {
    const p = this.#placing(channel);
    const s = Math.max(0, p.tick(start));
    return [s, Math.max(s, p.tick(end)), p];
  }

  async edges(channel: number, start: number, end: number, signal?: AbortSignal): Promise<Edges> {
    const [s, e, p] = this.#span(channel, start, end);
    const got = await this.#inner.edges(channel, s, e, signal);
    if (p.still) return got;
    const listed = listedOnAxis(got.listed, p.place);
    return { ...got, ticks: got.ticks.map(p.place), ...(listed && { listed }) };
  }

  async edgeCount(channel: number, start: number, end: number, signal?: AbortSignal): Promise<number> {
    const [s, e] = this.#span(channel, start, end);
    if (this.#inner.edgeCount) return this.#inner.edgeCount(channel, s, e, signal);
    return (await this.#inner.edges(channel, s, e, signal)).ticks.length;
  }

  /** A moved channel's cycles are its source's: a move changes none of its source's ticks. */
  cycles(channel: number, ask: CyclesAsk, signal?: AbortSignal): Promise<Cycles> {
    const [start, end] = this.#span(channel, ask.start, ask.end);
    const [, closing] = this.#span(channel, ask.start, ask.closing);
    return cyclesIn(this.#inner, channel, this.#base.channels[channel], { ...ask, start, end, closing }, signal);
  }

  /** The capture's, which are asked for with its moves. */
  get pairs(): Source["pairs"] {
    const inner = this.#inner;
    return inner.pairs && ((ask) => inner.pairs!(ask));
  }

  get lengthDots(): Source["lengthDots"] {
    const inner = this.#inner;
    if (!inner.lengthDots) return undefined;
    return async (channel, ask, signal) => {
      const d = this.offsets[channel];
      const got = await inner.lengthDots!(channel, { ...ask, start: ask.start - d, end: ask.end - d }, signal);
      return got && { ...got, start: got.start + d, end: got.end + d, labels: got.labels.map((l) => ({ ...l, from: l.from + d })) };
    };
  }

  async pulseNear(channel: number, ask: PulseAsk): Promise<Pulse | null> {
    const d = this.offsets[channel];
    const got = await this.#inner.pulseNear!(channel, { ...ask, start: ask.start - d, end: ask.end - d });
    return got && { ...got, from: got.from + d, to: got.to + d };
  }

  /** The capture's over the same time. Only a channel whose info gives `statistics` is asked. */
  statistics(channel: number, start: number, end: number, atMost: number, signal?: AbortSignal): Promise<SpanStatistics> {
    const [s, e] = this.#span(channel, start, end);
    return this.#inner.statistics!(channel, s, e, atMost, signal);
  }

  figures(channel: number, figure: string, spans: Float64Array, atMost: number, signal?: AbortSignal): Promise<Float64Array> {
    return this.#inner.figures!(channel, figure, this.#spans(channel, spans), atMost, signal);
  }

  /** Pairs are asked for with their moves, as `pairs` has it. */
  totals(ask: TotalsAsk): Promise<TotalsReading> {
    const { channel, over } = ask;
    return this.#inner.totals!(over instanceof Float64Array ? { ...ask, over: this.#spans(channel, over) } : ask);
  }

  #spans(channel: number, spans: Float64Array): Float64Array {
    return spansBy(spans, (start, end) => this.#span(channel, start, end));
  }

  async swings(channel: number, levels: readonly [string, string], start: number, end: number, atMost: number, signal?: AbortSignal): Promise<Swings> {
    const [s, e, p] = this.#span(channel, start, end);
    return placed(await this.#inner.swings!(channel, levels, s, e, atMost, signal), p.place);
  }

  level(channel: number, text: string, shown: string): Promise<Level | null> {
    return this.#inner.level!(channel, text, shown);
  }

  rests(channel: number, apart: number, signal?: AbortSignal): Promise<Rests | null> {
    return this.#inner.rests!(channel, apart, signal);
  }

  async crossingTrace(channel: number, at: Thresholds, grid: Grid, signal?: AbortSignal): Promise<CrossingTrace> {
    const { place, times } = this.#placing(channel);
    const own = { ...grid, x0: (grid.x0 - place(0)) / times, per: grid.per / times };
    return placedTrace(await this.#inner.crossingTrace!(channel, at, own, signal), times, place);
  }

  async crossingNear(channel: number, at: Thresholds, tick: number, within: number, signal?: AbortSignal): Promise<Crossing | null> {
    const p = this.#placing(channel);
    const got = await this.#inner.crossingNear!(channel, at, p.tick(tick), within / p.times, signal);
    return got && { ...got, tick: p.place(got.tick) };
  }

  crossingCount(channel: number, at: Thresholds, signal?: AbortSignal): Promise<number> {
    return this.#inner.crossingCount!(channel, at, signal);
  }

  /** A stretched channel's buckets aren't a whole number of ticks. */
  async overview(channel: number, start: number, end: number, maxBucket: number, signal?: AbortSignal): Promise<Overview | null> {
    const [s, e, p] = this.#span(channel, start, end);
    const got = await this.#inner.overview(channel, s, e, p.times === 1 ? maxBucket : maxBucket / p.times, signal);
    if (!got || p.still) return got;
    const listed = listedOnAxis(got.listed, p.place);
    return { ...got, start: p.place(got.start), bucket: got.bucket * p.times, ...(listed && { listed }) };
  }

  async samples(channel: number, start: number, end: number, signal?: AbortSignal): Promise<Samples> {
    // Samples go by index: the moved channel's `first` places them.
    const [s, e, p] = this.#span(channel, start, end);
    const got = await this.#inner.samples(channel, s, e, signal);
    if (p.still || !got.listed) return got;
    return { ...got, listed: listedOnAxis(got.listed, p.place) };
  }
}

const UNMOVED: Lie = { align: 0, stretch: ALIKE };

/** Where a channel's ticks lie once it's moved and stretched, and where they came from. */
export interface Placing {
  /** Whether each lies where it did. */
  readonly still: boolean;
  /** How many times as long each tick is. */
  readonly times: number;
  place(tick: number): number;
  /** The channel's first tick that lies at `tick` or later. */
  tick(tick: number): number;
}

/** Of channel `c` at `lie`. Stretched, its ticks are counted from its source's tick 0, as the merge
 * counts them. */
export function placing(c: Channel, lie: Lie): Placing {
  const d = lie.align;
  const { num, den } = lie.stretch;
  if (num === den) return { still: d === 0, times: 1, place: (t) => t + d, tick: (t) => t - d };
  const { origin } = c.kind === "unavailable" ? { origin: 0 } : mapOf(c);
  const from = { align: placeOf(lie, origin), stretch: lie.stretch };
  return { still: false, times: num / den, place: (t) => placeOf(from, t - origin), tick: (t) => origin + tickAt(from, Math.ceil(t)) };
}

/** `info` with each channel as it lies. */
export function shaped(info: RecordingInfo, lies: readonly Lie[]): RecordingInfo {
  const channels = info.channels.map((c, i): Channel => {
    const lie = lies[i] ?? UNMOVED;
    const p = placing(c, lie);
    // A channel this version can't read has nothing to move.
    if (p.still || c.kind === "unavailable") return c;
    // Its source's ticks stay its own: the source's tick 0 moves. A digital channel's other ticks,
    // its gaps' among them, are on the axis already, and its map works them back to its source's.
    // With no map they are its source's, moved: a time between two of them is the same.
    const map = mapOf(c);
    const alike = p.times === 1;
    const moved = { ...map, origin: p.place(map.origin), ...(!alike && { m: product(map.m, lie.stretch) }) };
    if (c.kind === "digital") {
      const gaps = c.gaps?.map((g) => ({ ...g, from: p.place(g.from), to: p.place(g.to) }));
      return { ...c, start: p.place(c.start ?? 0), end: p.place(c.end), ...((c.map || !alike) && { map: moved }), ...(gaps && { gaps }) };
    }
    return { ...c, map: moved, end: p.place(c.end) };
  });
  const stretched = info.sources?.map((s, k) => {
    const i = info.channels.findIndex((c) => (c.source ?? 0) === k);
    const by = (lies[i] ?? UNMOVED).stretch;
    if (by.num === by.den) return s;
    const { num, den } = product({ num: s.stretch?.[0] ?? 1, den: s.stretch?.[1] ?? 1 }, by);
    return { ...s, stretch: [num, den] as const };
  });
  return { ...info, channels, ...(stretched && { sources: stretched }), length: Math.max(info.length, ...channels.map((c) => c.end)) };
}

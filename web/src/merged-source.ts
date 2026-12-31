// Several recordings on one time axis: the merge's preview, drawn from each input as converted.
// The axis ticks at the least common multiple of the inputs' tick rates, or at the fastest of them
// where the multiple puts a term past 2^53, as `tickwave merge` chooses it. Each input's tick `t`
// lies at merged tick `floor(t × q)`, `q` the merged rate over the input's, a whole number at the
// multiple. Every input starts at tick 0; a view shaping the preview moves each one by its
// alignment. Nothing is resampled: every edge and sample keeps its tick, mapped.

import type { TotalsAsk, TotalsReading } from "./pairs.ts";
import type { Cycles, CyclesAsk } from "./readouts.ts";
import type { Grid } from "./render/columns.ts";
import { channelStart, cut, cyclesIn, firstAt, listedOnAxis, mapOf, mulDivFloor, placed, placedTrace, product, spansBy, tickOf, type Channel, type Crossing, type CrossingTrace, type DigitalChannel, type Edges, type Gap, type Level, type Overview, type Ratio, type RecordingInfo, type Rests, type Samples, type Source, type SpanStatistics, type Swings, type Thresholds } from "./source.ts";

export interface MergeInput {
  readonly source: Source;
  readonly info: RecordingInfo;
  /** The input's file name without its extension, which prefixes a channel name another input took. */
  readonly stem: string;
}

/** Where a merged channel comes from. */
interface Origin {
  readonly input: number;
  readonly channel: number;
}

function gcd(a: bigint, b: bigint): bigint {
  while (b !== 0n) [a, b] = [b, a % b];
  return a;
}

const SAFE = BigInt(Number.MAX_SAFE_INTEGER);

/** The least common multiple of tick rates, in lowest terms: every rate divides it a whole number
 * of times. Throws where a term passes 2^53. */
export function mergedTimebase(rates: readonly Ratio[]): Ratio {
  let num = 1n;
  let den = 0n;
  for (const r of rates) {
    const g = gcd(BigInt(r.num), BigInt(r.den));
    const [n, d] = [BigInt(r.num) / g, BigInt(r.den) / g];
    num = (num / gcd(num, n)) * n;
    den = gcd(den, d);
  }
  if (num > SAFE) throw new RangeError(`the inputs' tick rates have no common rate below 2^53 ticks a second`);
  return { num: Number(num), den: Number(den) };
}

/** The fastest of `rates`, in lowest terms. */
function fastestRate(rates: readonly Ratio[]): Ratio {
  const faster = (a: Ratio, b: Ratio) => BigInt(a.num) * BigInt(b.den) > BigInt(b.num) * BigInt(a.den);
  const fastest = rates.reduce((a, b) => (faster(b, a) ? b : a));
  const g = gcd(BigInt(fastest.num), BigInt(fastest.den));
  return { num: Number(BigInt(fastest.num) / g), den: Number(BigInt(fastest.den) / g) };
}

/** The axis of a merge of `infos`: the least common multiple of their rates, or the fastest of them
 * where the multiple puts a term past 2^53 (FORMAT.md, "Times"). */
export function mergeAxis(infos: readonly RecordingInfo[]): Ratio {
  const rates = infos.map((i) => i.timebase);
  try {
    const multiple = mergedTimebase(rates);
    const held = infos.every(({ timebase, channels, sources = [] }) => {
      const q = quotient(multiple, timebase);
      // Throws where an `m` has such a term.
      for (const c of channels) if (c.kind !== "unavailable") product(mapOf(c).m, q);
      const ticks = [...channels.map((c) => c.end), ...sources.flatMap((s) => [s.origin, s.align ?? 0])];
      return ticks.every((t) => Number.isSafeInteger(scaled(t, q)));
    });
    if (held) return multiple;
  } catch {
    // Nor does the multiple serve then.
  }
  return fastestRate(rates);
}

/** `a / b` in lowest terms, exactly. */
function quotient(a: Ratio, b: Ratio): Ratio {
  const [n, d] = [BigInt(a.num) * BigInt(b.den), BigInt(a.den) * BigInt(b.num)];
  const g = gcd(n, d);
  if (n / g > SAFE || d / g > SAFE) throw new RangeError(`${a.num}/${a.den} over ${b.num}/${b.den} has a term past 2^53`);
  return { num: Number(n / g), den: Number(d / g) };
}

/** `floor(t × q)`, exactly. */
function scaled(t: number, q: Ratio): number {
  return mulDivFloor(t, q.num, q.den);
}

/** The least input tick `t` with `floor(t × q)` at or past merged tick `x`: `ceil(x / q)`. */
function inputAtOrAfter(x: number, q: Ratio): number {
  return -scaled(-x, { num: q.den, den: q.num });
}

// Where `q` is a whole number, a merged tick works back to its source's through the merged channel's
// mapping, as the input's does through its own. Where it isn't, `scaled` rounds a tick the input's
// mapping rounded before it, so the merged channel states its source's ticks.

/** Digital channel `c`'s `gaps`, its own or an answer's, on the merge's axis. */
function mergedGaps(c: DigitalChannel, gaps: readonly Gap[], q: Ratio): Gap[] {
  const own = (t: number, stated?: number) => tickOf(mapOf(c), t, stated).source;
  return gaps.map((g) => ({
    ...g,
    from: scaled(g.from, q),
    to: scaled(g.to, q),
    ...(q.den !== 1 && { sourceTicks: [own(g.from, g.sourceTicks?.[0]), own(g.to, g.sourceTicks?.[1])] as const }),
  }));
}

/** Each channel's name, a later input's clashing one prefixed with its stem, numbered on if that
 * clashes too. */
function uniqueNames(inputs: readonly MergeInput[]): string[] {
  const taken = new Set<string>();
  const names: string[] = [];
  for (const input of inputs) {
    for (const c of input.info.channels) {
      let name = c.name;
      for (let n = 1; taken.has(name); n++) name = `${n === 1 ? input.stem : `${input.stem}-${n}`}/${c.name}`;
      taken.add(name);
      names.push(name);
    }
  }
  return names;
}

export class MergedSource implements Source {
  readonly #inputs: readonly MergeInput[];
  readonly #origins: readonly Origin[];
  readonly #names: readonly string[];
  readonly #ratios: readonly Ratio[];
  readonly #timebase: Ratio;
  #info: RecordingInfo;

  /** `noted` where notes come along, for a view to keep them room. */
  constructor(inputs: readonly MergeInput[], noted = false) {
    if (inputs.length === 0) throw new RangeError("a merge needs an input");
    this.#inputs = inputs;
    this.#origins = inputs.flatMap((input, i) => input.info.channels.map((_, c) => ({ input: i, channel: c })));
    this.#names = uniqueNames(inputs);
    this.#timebase = mergeAxis(inputs.map((i) => i.info));
    this.#ratios = inputs.map((i) => quotient(this.#timebase, i.info.timebase));
    this.#info = { ...this.#merged(), ...(noted && { bundled: true }) };
  }

  /** Merged ticks one tick of each input spans: a whole number at the least common multiple. */
  get ratios(): readonly Ratio[] {
    return this.#ratios;
  }

  /** The input and channel index merged channel `channel` comes from. */
  origin(channel: number): Origin {
    return this.#origins[channel];
  }

  get mergedInfo(): RecordingInfo {
    return this.#info;
  }

  /** The names its channels show under (`RecordingInfo.shown`), which the page has to ask for. */
  set shown(shown: readonly string[]) {
    this.#info = { ...this.#info, shown };
  }

  #merged(): RecordingInfo {
    // Each input's sources, restated on the merged axis as the merge restates them: an origin or
    // align `x` at `floor(x × q)`, and each tick `q` times as long. An input that is itself merged
    // has several.
    const all = this.#inputs.every((i) => i.info.sources?.length);
    const first: number[] = [];
    const sources = this.#inputs.flatMap((input, i) => {
      first.push(first.length === 0 ? 0 : first[i - 1] + (this.#inputs[i - 1].info.sources?.length ?? 1));
      const q = this.#ratios[i];
      return (input.info.sources ?? []).map((s) => ({ ...s, origin: scaled(s.origin, q), ...(s.align && { align: scaled(s.align, q) }) }));
    });
    // Each input's names, as the merge gives them, for its derived channels' operands.
    const renamed = this.#inputs.map(() => new Map<string, string>());
    this.#origins.forEach(({ input, channel }, i) => renamed[input].set(this.#inputs[input].info.channels[channel].name, this.#names[i]));
    const channels = this.#origins.map(({ input, channel }, i): Channel => {
      const c = this.#inputs[input].info.channels[channel];
      const q = this.#ratios[input];
      const name = this.#names[i];
      const source = first[input] + (c.source ?? 0);
      if (c.kind === "unavailable") return { ...c, name, source, end: scaled(c.end, q) };
      // The source's ticks stay its own, each `q` times as long, its tick 0 restated.
      const map = mapOf(c);
      const merged = { origin: scaled(map.origin, q), offset: map.offset, m: product(map.m, q) };
      if (c.kind === "digital") {
        const own = (t: number, stated?: number) => tickOf(map, t, stated).source;
        return {
          ...c,
          name,
          source,
          start: scaled(channelStart(c), q),
          end: scaled(c.end, q),
          ...(c.gaps && { gaps: mergedGaps(c, c.gaps, q) }),
          ...(c.levels && { levels: { ...c.levels, of: renamed[input].get(c.levels.of) ?? c.levels.of } }),
          map: merged,
          ...(q.den !== 1 && { sourceTicks: [own(channelStart(c), c.sourceTicks?.[0]), own(c.end, c.sourceTicks?.[1])] as const }),
        };
      }
      return {
        ...c,
        name,
        source,
        map: merged,
        end: scaled(c.end, q),
        ...(c.derived && { derived: { ...c.derived, operands: c.derived.operands.map((n) => renamed[input].get(n) ?? n) } }),
      };
    });
    return {
      title: this.#inputs.map((i) => i.info.title).join(" + "),
      timebase: this.#timebase,
      length: Math.max(1, ...channels.map((c) => c.end)),
      channels,
      ...(all && { sources }),
    };
  }

  info(): Promise<RecordingInfo> {
    return Promise.resolve(this.#info);
  }

  async prefetch(): Promise<void> {
    await Promise.all(this.#inputs.map((i) => i.source.prefetch()));
  }

  close(): void {
    for (const { source } of this.#inputs) source.close?.();
  }

  /** `[start, end)` on the input's own ticks, covering every input tick the merged span touches. */
  #span(channel: number, start: number, end: number): { input: MergeInput; c: number; s: number; e: number; q: Ratio } {
    const { input, channel: c } = this.#origins[channel];
    const q = this.#ratios[input];
    const s = Math.max(0, inputAtOrAfter(start, q));
    return { input: this.#inputs[input], c, s, e: Math.max(s, inputAtOrAfter(end, q)), q };
  }

  async edges(channel: number, start: number, end: number, signal?: AbortSignal): Promise<Edges> {
    const { input, c, s, e, q } = this.#span(channel, start, end);
    const got = await input.source.edges(c, s, e, signal);
    const ticks = got.ticks.map((t) => scaled(t, q));
    // An input tick before `start` can map into the merged span's first tick, and the level at
    // `start` then counts the edges before it.
    let lo = 0;
    while (lo < ticks.length && ticks[lo] < start) lo++;
    let hi = ticks.length;
    while (hi > lo && ticks[hi - 1] >= end) hi--;
    const edges = { level: (got.level ^ (lo & 1)) as 0 | 1, ticks, ...(got.sourceTicks && { sourceTicks: got.sourceTicks }) };
    let listed = listedOnAxis(got.listed, (t) => scaled(t, q));
    const ic = input.info.channels[c];
    if (q.den !== 1 && ic.kind === "digital") {
      const own = (t: number) => firstAt(mapOf(ic), t);
      edges.sourceTicks ??= got.ticks.map(own);
      const { gaps, start: first, sourceStart } = got.listed ?? {};
      listed &&= { ...listed, ...(gaps && { gaps: mergedGaps(ic, gaps, q) }), ...(first !== undefined && { sourceStart: sourceStart ?? own(first) }) };
    }
    return { ...edges, ...cut(edges, lo, hi), ...(listed && { listed }) };
  }

  /**
   * The input's count over the same edges: merged ticks are whole, so [start, end) holds those at
   * [⌈start⌉, ⌈end⌉), which come from the input's ticks at or past `inputAtOrAfter` of each.
   * Where the input can't count, the edges are read. `cycles` reads the span alike.
   */
  async edgeCount(channel: number, start: number, end: number, signal?: AbortSignal): Promise<number> {
    const { input, c, s, e } = this.#span(channel, Math.ceil(start), Math.ceil(end));
    if (!input.source.edgeCount) return (await this.edges(channel, Math.ceil(start), Math.ceil(end), signal)).ticks.length;
    return input.source.edgeCount(c, s, e, signal);
  }

  /** The input's over the same edges, which `edgeCount` counts: they are in the source's ticks,
   * which a merge leaves as they are. */
  cycles(channel: number, ask: CyclesAsk, signal?: AbortSignal): Promise<Cycles> {
    const { input, c, s: start, e: end } = this.#span(channel, Math.ceil(ask.start), Math.ceil(ask.end));
    const { e: closing } = this.#span(channel, Math.ceil(ask.start), Math.ceil(ask.closing));
    return cyclesIn(input.source, c, input.info.channels[c], { ...ask, start, end, closing }, signal);
  }

  /** The input's over the same time, each end to within one of the input's ticks. Only a channel
   * whose info gives `statistics` is asked. */
  statistics(channel: number, start: number, end: number, atMost: number, signal?: AbortSignal): Promise<SpanStatistics> {
    const { source, c, s, e } = this.#sampled(channel, start, end);
    return source.statistics!(c, s, e, atMost, signal);
  }

  figures(channel: number, figure: string, spans: Float64Array, atMost: number, signal?: AbortSignal): Promise<Float64Array> {
    const { source, c, spans: own } = this.#sampledIn(channel, spans);
    return source.figures!(c, figure, own, atMost, signal);
  }

  /** Of stretches alone: there are no pairs here. */
  totals(ask: TotalsAsk): Promise<TotalsReading> {
    const { source, c, spans } = this.#sampledIn(ask.channel, ask.over as Float64Array);
    return source.totals!({ ...ask, channel: c, over: spans });
  }

  #sampledIn(channel: number, spans: Float64Array): { source: Source; c: number; spans: Float64Array } {
    const { input, channel: c } = this.#origins[channel];
    const own = spansBy(spans, (start, end) => {
      const { s, e } = this.#sampled(channel, start, end);
      return [s, e];
    });
    return { source: this.#inputs[input].source, c, spans: own };
  }

  /** As `statistics` takes the same time: its times are in the source's ticks, which a merge leaves
   * as they are. */
  async swings(channel: number, levels: readonly [string, string], start: number, end: number, atMost: number, signal?: AbortSignal): Promise<Swings> {
    const { source, c, s, e, q } = this.#sampled(channel, start, end);
    return placed(await source.swings!(c, levels, s, e, atMost, signal), (t) => scaled(t, q));
  }

  level(channel: number, text: string, shown: string): Promise<Level | null> {
    const { input, channel: c } = this.#origins[channel];
    return this.#inputs[input].source.level!(c, text, shown);
  }

  rests(channel: number, apart: number, signal?: AbortSignal): Promise<Rests | null> {
    const { source, c } = this.#sampled(channel, 0, 0);
    return source.rests!(c, apart, signal);
  }

  /** To within one of the input's ticks. */
  async crossingTrace(channel: number, at: Thresholds, grid: Grid, signal?: AbortSignal): Promise<CrossingTrace> {
    const { source, c, q } = this.#sampled(channel, 0, 0);
    const times = q.num / q.den;
    const got = await source.crossingTrace!(c, at, { ...grid, x0: grid.x0 / times, per: grid.per / times }, signal);
    return placedTrace(got, times, (t) => scaled(t, q));
  }

  async crossingNear(channel: number, at: Thresholds, tick: number, within: number, signal?: AbortSignal): Promise<Crossing | null> {
    const { source, c, s, q } = this.#sampled(channel, tick, tick);
    const got = await source.crossingNear!(c, at, s, (within * q.den) / q.num, signal);
    return got && { ...got, tick: scaled(got.tick, q) };
  }

  crossingCount(channel: number, at: Thresholds, signal?: AbortSignal): Promise<number> {
    const { source, c } = this.#sampled(channel, 0, 0);
    return source.crossingCount!(c, at, signal);
  }

  #sampled(channel: number, start: number, end: number): { source: Source; c: number; s: number; e: number; q: Ratio } {
    const { input, channel: c } = this.#origins[channel];
    const q = this.#ratios[input];
    const s = Math.max(0, mulDivFloor(Math.floor(start), q.den, q.num));
    return { source: this.#inputs[input].source, c, s, e: Math.max(s, inputAtOrAfter(Math.ceil(end), q)), q };
  }

  async overview(channel: number, start: number, end: number, maxBucket: number, signal?: AbortSignal): Promise<Overview | null> {
    const { input, c, s, e, q } = this.#span(channel, start, end);
    // A bucket of the input's is a whole number of merged ticks only where q is whole; otherwise
    // the caller reads edges or samples.
    if (q.den !== 1) return null;
    const got = await input.source.overview(c, s, e, Math.floor(maxBucket / q.num), signal);
    if (!got) return got;
    const listed = listedOnAxis(got.listed, (t) => scaled(t, q));
    return { ...got, bucket: got.bucket * q.num, start: got.start * q.num, ...(listed && { listed }) };
  }

  async samples(channel: number, start: number, end: number, signal?: AbortSignal): Promise<Samples> {
    // Samples go by index: the merged channel's `first`, `period` and `map` place them.
    const { input, c, s, e, q } = this.#span(channel, start, end);
    const got = await input.source.samples(c, s, e, signal);
    return got.listed ? { ...got, listed: listedOnAxis(got.listed, (t) => scaled(t, q)) } : got;
  }
}

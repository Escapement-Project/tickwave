// One channel's data for the renderer. It keeps the last tile that arrived and fetches a new one
// when the view outgrows it; drawing never waits on a fetch. Until the new tile arrives, the old
// one draws at whatever scale it has, and a coarse tile of the whole channel fills what it leaves.

import {
  axisPeriod,
  channelStart,
  isAbort,
  listedOnAxis,
  RETRY_MS,
  type AnalogChannel,
  type AnalogOverview,
  type Channel,
  type DigitalOverview,
  type Edges,
  type Samples,
  type Source,
} from "../source.ts";
import type { Placing } from "../shaped-source.ts";
import type { ValueRange } from "./scale.ts";
import { counts } from "./shade.ts";

export type Tile =
  | { readonly kind: "edges"; readonly start: number; readonly end: number; readonly data: Edges }
  | { readonly kind: "digital-overview"; readonly start: number; readonly end: number; readonly asked: number; readonly data: DigitalOverview }
  | { readonly kind: "samples"; readonly start: number; readonly end: number; readonly data: Samples }
  | { readonly kind: "analog-overview"; readonly start: number; readonly end: number; readonly asked: number; readonly data: AnalogOverview };

/** A tile of an overview's buckets. */
type Overviewed = Extract<Tile, { readonly asked: number }>;

/** A digital channel's tile. */
export type DigitalTile = Extract<Tile, { readonly kind: "edges" | "digital-overview" }>;

/** An analog one's. */
export type AnalogTile = Extract<Tile, { readonly kind: "samples" | "analog-overview" }>;

/** A row's tile of its finest overview level, where its edges or samples are too many to read, is
 * `dense`. */
type Mode = "edges" | "overview" | "samples" | "dense";

/** A tile and the ticks it draws over. */
export interface Layer {
  readonly tile: Tile;
  readonly start: number;
  readonly end: number;
}

/** Ticks a value of the tile stands for: a bucket, or 0 where it holds every edge or sample. */
export function grain(t: Tile): number {
  return t.kind === "edges" || t.kind === "samples" ? 0 : t.data.bucket;
}

/** An analog row reads samples until a column holds this many. */
const SAMPLES_PER_COLUMN = 32;

/**
 * The most edges a digital row reads for a view, and an analog row samples. Past it, by the index's
 * count or the header's, the row keeps its finest overview level, each bucket across the columns it
 * spans, until the view narrows enough: a burst far denser than the channel's average density, or a
 * channel whose finest level is coarse, never makes a zoom decode it whole. The view core's columns
 * keep the same bound on edges (crates/view/src/query.rs `EDGES_AT_MOST`).
 */
export const EDGES_AT_MOST = 2 ** 21;

/** The most edges and samples a plot's rows read for a view and keep from the views before it,
 * between them: 256 MiB of ticks, which 16 rows can take at `EDGES_AT_MOST` each, as many as an
 * instrument's analog channels. The strip over them keeps as much again at most. */
export const TOGETHER_AT_MOST = 2 ** 25;

/** At most how many edges or samples a row reads or keeps for a view, given the most it may read. */
export type Want = (most: number) => number;

/**
 * The most each row may read where they want `wants` between them (`Track.wants`): `EDGES_AT_MOST`,
 * or half of it, half of that and so on until they fit in `TOGETHER_AT_MOST`. So the rows that want
 * the most draw a coarser level, and rows that want alike draw alike.
 */
export function shareOf(wants: readonly Want[]): number {
  let most = EDGES_AT_MOST;
  while (most > 1 && wants.reduce((sum, want) => sum + want(most), 0) > TOGETHER_AT_MOST) most /= 2;
  return most;
}

/** How many edges or samples a tile holds. */
function held(t: Tile | null): number {
  return t?.kind === "edges" ? t.data.ticks.length : t?.kind === "samples" ? t.data.values.length : 0;
}

/** The most edges a bucket of each density can hold (shade.ts `counts`): Infinity for one it can't
 * read, so the row asks the index. */
const MOST = Float64Array.from({ length: 256 }, (_, d) => (d === 0 ? 0 : Number(counts(d)?.[1] ?? Infinity)));

/** At most how many samples analog channel `c` has in [start, end). */
function samplesIn(c: AnalogChannel, start: number, end: number): number {
  return Math.min(c.count, Math.max(0, Math.ceil((end - start) / axisPeriod(c)) + 1));
}

type Pending = { mode: Mode; start: number; end: number; per: number; most: number; abort: AbortController; since: number };

/** Each tile laid somewhere else: the one read, and where the channel lay then. A drag lays the row out
 * a frame at a time, and each goes by the read, so nothing rounded adds up. */
const asRead = new WeakMap<Tile, { readonly read: Tile; readonly was: Placing }>();

/** `t`, of a channel that lay at `was`, where it lies `now`, as `ShapedSource` lays an answer: the gaps
 * it lists with it, and no source tick. Samples go by index, so theirs move with the channel's first
 * sample. */
function laid(t: Tile, was: Placing, now: Placing): Tile {
  const from = asRead.get(t) ?? { read: t, was };
  const place = (x: number) => now.place(from.was.tick(x));
  const { read } = from;
  const moves = listedOnAxis(read.data.listed, place);
  const listed = moves && { listed: moves };
  const ends = { start: place(read.start), end: place(read.end) };
  const bucketed = <D extends DigitalOverview | AnalogOverview>(d: D): D => ({ ...d, start: place(d.start), bucket: (d.bucket / from.was.times) * now.times, ...listed });
  const out = ((): Tile => {
    switch (read.kind) {
      case "edges":
        return { ...read, ...ends, data: { ...read.data, ticks: read.data.ticks.map(place), ...listed } };
      case "samples":
        // The columns' runs are kept by this object (columns.ts, `tileRuns`).
        return { ...read, ...ends, data: listed ? { ...read.data, ...listed } : read.data };
      case "digital-overview":
        return { ...read, ...ends, data: bucketed(read.data) };
      case "analog-overview":
        return { ...read, ...ends, data: bucketed(read.data) };
    }
  })();
  asRead.set(out, from);
  return out;
}

export class Track {
  readonly source: Source;
  readonly index: number;
  channel: Channel;
  tile: Tile | null = null;
  /** Whether the last read failed: cleared by the next that lands. */
  failed = false;
  /** The most the row might read when it read `tile`. */
  #tileMost = 0;
  /** The finest tile yet that covers the whole channel. */
  #base: Tile | null = null;
  /** The finest overview that covers it: the base once the edges or samples there are too many. */
  #level: Overviewed | null = null;
  #pending: Pending | null = null;
  #retryAt = 0;
  /** A request for buckets no larger than this came back null: there is no level that fine. */
  #noOverviewAtOrBelow = 0;
  /** When the base's read began, while it is out: until it lands, comes back null or fails. */
  #baseSince: number | null = null;
  #begun = false;
  /** `wholeRange`'s answer, and the base it came from. */
  #whole: { of: Tile; range: ValueRange } | null = null;
  /** The finest overview level's buckets, once a request has met it. */
  #finest = Infinity;
  /** The channel turned out to have no overview at all. */
  #noLevel = false;
  /** The channel whole, which `whole` keeps to whatever the row reads, and the read it last asked
   * for, done or under way. */
  #over: Tile | null = null;
  #overAsked: Pending | null = null;
  /** The last read whose edges the index counted: its span, the view's ticks a column then, and the
   * count. A view whose read lies inside it, at no more than twice as fine, is `dense` where that is
   * more than the row may read. */
  #counted: { start: number; end: number; per: number; count: number } | null = null;
  readonly #changed: () => void;
  readonly #failed: (e: unknown) => void;

  constructor(source: Source, index: number, channel: Channel, changed: () => void, failed: (e: unknown) => void) {
    this.source = source;
    this.index = index;
    this.channel = channel;
    this.#changed = changed;
    this.#failed = failed;
  }

  /** Asks for the base, once: called as the row is first laid out, not at its first draw. A first
   * draw comes from the base, and the draw that asks would leave it a frame later. A channel this
   * version can't read has none. */
  begin(): void {
    if (this.#begun || this.channel.kind === "unavailable") return;
    this.#begun = true;
    this.#baseSince = performance.now();
    void this.#fetchBase();
  }

  /** Lets go of what the row read past its base, and stops a read under way: it is laid out no
   * more. */
  rest(): void {
    this.#pending?.abort.abort();
    this.#pending = null;
    this.tile = null;
    this.#base = this.#level ?? this.#base;
  }

  /** The channel, which lay at `was`, is now `channel` and lies at `now`: the tiles in hand go with it,
   * so the row draws on while a read lands where the channel now is. One under way would land where it
   * was. */
  lay(channel: Channel, was: Placing, now: Placing): void {
    this.channel = channel;
    if (this.tile) this.tile = laid(this.tile, was, now);
    if (this.#base) this.#base = laid(this.#base, was, now);
    if (this.#level) this.#level = laid(this.#level, was, now) as Overviewed;
    if (this.#over) this.#over = laid(this.#over, was, now);
    this.#overAsked?.abort.abort();
    this.#overAsked = null;
    this.#counted = null;
    this.#pending?.abort.abort();
    this.#pending = null;
  }

  /**
   * An analog channel's least and greatest values, from the base, the coarsest tile the row reads
   * that covers the channel: its overview's buckets, or its samples where it has no overview.
   * Every level's buckets hold the same least and greatest. Infinity and -Infinity where none holds
   * a value; null until the base lands.
   */
  wholeRange(): ValueRange | null {
    const b = this.#base;
    if (!b || this.channel.kind !== "analog") return null;
    if (this.#whole?.of === b) return this.#whole.range;
    let [lo, hi] = [Infinity, -Infinity];
    const [mins, maxes] = b.kind === "analog-overview" ? [b.data.min, b.data.max] : b.kind === "samples" ? [b.data.values, b.data.values] : [[], []];
    for (const v of mins) if (v < lo) lo = v;
    for (const v of maxes) if (v > hi) hi = v;
    this.#whole = { of: b, range: { lo, hi } };
    return this.#whole.range;
  }

  /** The channel whole, for the strip: what the row reads there at `per` ticks a column, of `most`
   * edges or samples at most. What the row has read is taken, and what it hasn't is asked for once
   * the row's own read is over. The coarser level stands meanwhile; null until the base lands. */
  whole(per: number, most: number): Tile | null {
    const c = this.channel;
    const [start, end] = [channelStart(c), c.end];
    const mode = this.#mode(start, end, per, most);
    const fits = (t: Tile | null) => t !== null && this.#fits(t, mode, start, end, per, most);
    if (fits(this.#over)) return this.#over;
    if (fits(this.tile)) return (this.#over = this.tile);
    const based = this.#level !== null || (c.kind === "digital" && this.#begun && this.baseSettled);
    if (based && !this.busy && this.#overAsked?.per !== per && performance.now() >= this.#retryAt) {
      this.#overAsked?.abort.abort();
      void this.#fetchWhole((this.#overAsked = { mode, start, end, per, most, abort: new AbortController(), since: performance.now() }));
    }
    return this.#over ?? this.#level;
  }

  get busy(): boolean {
    return this.#pending !== null;
  }

  /** Whether the base's read is over: it landed, came back null (no overview) or failed. */
  get baseSettled(): boolean {
    return this.#baseSince === null;
  }

  /** When the read under way began, the base's included, in `performance.now()` time; null when
   * none is. */
  get waitingSince(): number | null {
    const [p, b] = [this.#pending?.since ?? null, this.#baseSince];
    return p === null ? b : b === null ? p : Math.min(p, b);
  }

  #mode(start: number, end: number, per: number, most: number): Mode {
    const c = this.channel;
    if (c.kind === "unavailable") return "overview";
    const [lo, hi] = this.#reads(start, end);
    if (c.kind === "digital") {
      if (per > this.#noOverviewAtOrBelow) return "overview";
      const n = this.#counted;
      return n && n.count > most && per > n.per / 2 && n.start <= lo && hi <= n.end ? "dense" : "edges";
    }
    if (per >= SAMPLES_PER_COLUMN * axisPeriod(c) && per > this.#noOverviewAtOrBelow) return "overview";
    return samplesIn(c, lo, hi) > most && !this.#noLevel ? "dense" : "samples";
  }

  /** What the row reads or keeps for the view [start, end) at `per` ticks a column: the tile it
   * holds, where it still fits, else what it can say of a read. An analog row knows its samples. A
   * digital one knows its edges once they are counted, and until then only a bound on them, so where
   * that is over the most it may read, it may read as much. Where a level it has met is fine enough,
   * it wants none. A source with no level, or that can't count, is read as it is, and isn't counted
   * here. */
  wants(start: number, end: number, per: number): Want {
    const c = this.channel;
    if (c.kind === "unavailable" || this.#noLevel || (c.kind === "digital" && !this.source.edgeCount)) return () => 0;
    const [lo, hi] = this.#reads(start, end);
    let n: number | null = null;
    return (most) => {
      const base = this.#base !== this.tile && held(this.#base) <= most ? held(this.#base) : 0;
      const mode = this.#mode(start, end, per, most);
      if (this.tile && this.#fits(this.tile, mode, start, end, per, most)) return base + held(this.tile);
      if (mode === "dense") return base;
      const level = this.#finest <= per && (c.kind === "digital" || per >= SAMPLES_PER_COLUMN * axisPeriod(c));
      n ??= level ? 0 : c.kind === "analog" ? samplesIn(c, lo, hi) : this.#atMost(lo, hi);
      return base + (n <= most ? n : c.kind === "analog" ? 0 : most);
    };
  }

  /** What a row reads for the view [start, end): a view's width either side, so a small pan draws
   * from what is here. */
  #reads(start: number, end: number): [number, number] {
    const width = end - start;
    return [Math.max(channelStart(this.channel), Math.floor(start - width)), Math.min(this.channel.end, Math.ceil(end + width))];
  }

  #covers(r: { readonly start: number; readonly end: number }, start: number, end: number): boolean {
    return r.start <= Math.max(channelStart(this.channel), start) && r.end >= Math.min(this.channel.end, end);
  }

  /** Whether `tile`, the row's, is what the view [start, end) at `per` ticks a column wants, holding
   * no more than `most`. One read under as low a bound holds what there is. */
  #fits(tile: Tile, mode: Mode, start: number, end: number, per: number, most: number): boolean {
    if (!this.#covers(tile, start, end)) return false;
    if (mode === "edges" || mode === "samples") return tile.kind === mode && (held(tile) <= most || this.#tileMost <= most);
    if (tile.kind !== "digital-overview" && tile.kind !== "analog-overview") return false;
    // The finest there is: levels are twice as coarse as each other at least.
    if (mode === "dense") return tile.data.bucket <= 2 * Math.max(1, this.#noOverviewAtOrBelow);
    // Zoomed out far past what was asked for, a coarser level may exist.
    return tile.data.bucket <= per && per <= tile.asked * 4;
  }

  /**
   * What to draw: the tile over the ticks it covers, and the base over the rest. An overview
   * coarser than a column still draws, each bucket across the columns it spans.
   */
  layers(): Layer[] {
    const t = this.tile;
    const b = this.#base;
    const out: Layer[] = [];
    if (b && b !== t) {
      if (!t) out.push({ tile: b, start: b.start, end: b.end });
      else {
        if (t.start > b.start) out.push({ tile: b, start: b.start, end: t.start });
        if (t.end < b.end) out.push({ tile: b, start: t.end, end: b.end });
      }
    }
    if (t) out.push({ tile: t, start: t.start, end: t.end });
    return out;
  }

  /** Whether the current tile is the one this view wants: always, for a channel this version
   * can't read, which reads nothing. */
  settled(start: number, end: number, per: number, most = EDGES_AT_MOST): boolean {
    if (this.channel.kind === "unavailable") return true;
    return this.tile !== null && this.#fits(this.tile, this.#mode(start, end, per, most), start, end, per, most) && this.#pending === null;
  }

  /** Starts a fetch if the current tile and any pending one do not fit the view, of `most` edges or
   * samples at most (`shareOf`). */
  need(start: number, end: number, per: number, most = EDGES_AT_MOST): void {
    if (this.channel.kind === "unavailable") return;
    if (held(this.#base) > most && this.#level) this.#base = this.#level;
    const mode = this.#mode(start, end, per, most);
    if (this.tile && this.#fits(this.tile, mode, start, end, per, most)) {
      this.#pending?.abort.abort();
      this.#pending = null;
      return;
    }
    const p = this.#pending;
    // A pending overview was asked for buckets no larger than p.per, so it fits a view at least that coarse.
    if (p && p.mode === mode && this.#covers(p, start, end) && (mode === "overview" ? p.per <= per && per <= p.per * 4 : mode === "dense" || p.most <= most)) {
      // Where no level is that fine, the read goes on to the edges or samples, as many as now.
      p.most = most;
      return;
    }
    p?.abort.abort();
    this.#pending = null;
    // Every redraw asks, and a pointer moving over the plot redraws: without the wait, a server
    // that keeps failing gets a read a frame.
    if (performance.now() < this.#retryAt) return;
    const [lo, hi] = this.#reads(start, end);
    const abort = new AbortController();
    const pending = { mode, start: lo, end: hi, per, most, abort, since: performance.now() };
    this.#pending = pending;
    const landed = (tile: Tile | null) => {
      if (!tile || this.#pending !== pending) return;
      this.#pending = null;
      this.tile = tile;
      this.#tileMost = pending.most;
      this.failed = false;
      this.#offerBase(tile);
      this.#changed();
    };
    void this.#fetch(pending).then(landed).catch((e) => {
      if (this.#pending === pending) this.#pending = null;
      if (isAbort(e)) return;
      this.#retryAt = performance.now() + RETRY_MS;
      this.failed = true;
      this.#failed(e);
    });
  }

  #offerBase(tile: Tile): void {
    if (!this.#covers(tile, channelStart(this.channel), this.channel.end)) return;
    if ("asked" in tile && !(this.#level && grain(this.#level) < grain(tile))) this.#level = tile;
    if (this.#base && grain(this.#base) < grain(tile)) return;
    this.#base = tile;
  }

  /** At most how many edges [start, end) holds, by the last count or a digital overview in hand that
   * covers it: Infinity where none does. */
  #atMost(start: number, end: number): number {
    const c = this.#counted;
    if (c && c.start <= start && end <= c.end) return Math.min(c.count, this.#byLevel(start, end));
    return this.#byLevel(start, end);
  }

  #byLevel(start: number, end: number): number {
    for (const t of [this.tile, this.#base]) {
      if (t?.kind !== "digital-overview" || !this.#covers(t, start, end)) continue;
      const { start: s0, bucket, density } = t.data;
      let n = 0;
      const last = Math.min(density.length, Math.ceil((end - s0) / bucket));
      for (let i = Math.max(0, Math.floor((start - s0) / bucket)); i < last && n <= EDGES_AT_MOST; i++) n += MOST[density[i]];
      return n;
    }
    return Infinity;
  }

  /** `ov`'s buckets, where it is the finest level met yet. */
  #met(ov: DigitalOverview | AnalogOverview): void {
    this.#finest = Math.min(this.#finest, ov.bucket);
  }

  /** The coarsest overview level, which is small: the base until a finer tile covers the channel. */
  async #fetchBase(): Promise<void> {
    try {
      const start = channelStart(this.channel);
      const end = this.channel.end;
      const ov = await this.source.overview(this.index, start, end, Infinity);
      this.#baseSince = null;
      if (!ov) {
        this.#changed();
        return;
      }
      this.#met(ov);
      this.#offerBase(
        ov.kind === "digital"
          ? { kind: "digital-overview", start, end, asked: Infinity, data: ov }
          : { kind: "analog-overview", start, end, asked: Infinity, data: ov },
      );
      this.failed = false;
      this.#changed();
    } catch (e) {
      this.#baseSince = null;
      if (isAbort(e)) return;
      this.failed = true;
      this.#failed(e);
    }
  }

  async #fetchWhole(p: Pending): Promise<void> {
    try {
      const tile = await this.#fetch(p);
      if (this.#overAsked !== p) return;
      this.#over = tile;
      this.#changed();
    } catch {
      if (this.#overAsked !== p) return;
      // The coarser level stands meanwhile, and what the row reads for itself says what failed.
      this.#overAsked = null;
      this.#retryAt = performance.now() + RETRY_MS;
    }
  }

  /** What `p` asks for; null where it was let go of meanwhile. */
  async #fetch(p: Pending): Promise<Tile | null> {
    const { signal } = p.abort;
    if (p.mode === "overview") {
      const ov = await this.source.overview(this.index, p.start, p.end, p.per, signal);
      if (ov) {
        this.#met(ov);
        const span = { start: p.start, end: p.end, asked: p.per };
        return ov.kind === "digital" ? { kind: "digital-overview", ...span, data: ov } : { kind: "analog-overview", ...span, data: ov };
      }
      this.#noOverviewAtOrBelow = Math.max(this.#noOverviewAtOrBelow, p.per);
      if (signal.aborted) return null;
      p.mode = this.channel.kind !== "analog" ? "edges" : samplesIn(this.channel, p.start, p.end) > p.most ? "dense" : "samples";
    }
    // The index's count, a round trip, only where the overview in hand can't rule the bound out.
    if (p.mode === "edges" && this.source.edgeCount && this.#atMost(p.start, p.end) > p.most) {
      const count = await this.source.edgeCount(this.index, p.start, p.end, signal);
      if (signal.aborted) return null;
      if (this.#pending === p) this.#counted = { start: p.start, end: p.end, per: p.per, count };
      if (count > p.most) p.mode = "dense";
    }
    if (p.mode === "dense") {
      // The finest level: the first a doubling bucket meets past the largest that met none, short
      // of the finest met yet (the base's, at first), else that one.
      let ov: DigitalOverview | AnalogOverview | null = null;
      for (let b = 2 * Math.max(1, this.#noOverviewAtOrBelow); !ov && b < this.#finest && b < 2 * this.channel.end; b *= 2) {
        ov = await this.source.overview(this.index, p.start, p.end, b, signal);
        if (!ov) this.#noOverviewAtOrBelow = Math.max(this.#noOverviewAtOrBelow, b);
      }
      ov ??= await this.source.overview(this.index, p.start, p.end, this.#finest, signal);
      if (ov) {
        this.#met(ov);
        this.#noOverviewAtOrBelow = Math.max(this.#noOverviewAtOrBelow, ov.bucket / 2);
        const span = { start: p.start, end: p.end, asked: ov.bucket };
        return ov.kind === "digital" ? { kind: "digital-overview", ...span, data: ov } : { kind: "analog-overview", ...span, data: ov };
      }
      // No level at all, which only a page's own source has: what there is, as much as it is.
      this.#noLevel = true;
      p.mode = this.channel.kind === "analog" ? "samples" : "edges";
      this.#counted = null;
    }
    const span = { start: p.start, end: p.end };
    if (p.mode === "edges") return { kind: "edges", ...span, data: await this.source.edges(this.index, p.start, p.end, signal) };
    return { kind: "samples", ...span, data: await this.source.samples(this.index, p.start, p.end, signal) };
  }
}

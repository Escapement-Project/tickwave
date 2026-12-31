// The row under the pointer, read from the data the row has drawn: an analog value, or the range one
// pixel draws; a digital pulse's level, width, period, frequency and duty, its spans marked on the
// trace. A pulse whose edges lie past the data drawn is finished once the pointer rests within it.
// The view's label and the inset's reading line both show what it reads.

import {
  analogFromOverview,
  analogFromSamples,
  complete,
  completePulse,
  denseFigures,
  denseFromEdges,
  denseFromOverview,
  knownSpan,
  pulseFigures,
  pulseFromEdges,
  type AnalogAt,
  type Known,
  type Pulse,
  type PulseFigures,
} from "./probe.ts";
import { formatValue } from "./readouts.ts";
import type { Plot, PointMark, PulseMark } from "./render/plot.ts";
import { lostIn } from "./render/row-trace.ts";
import type { Tile, Track } from "./render/track.ts";
import { lowerBound } from "./search.ts";
import { type Marked, of, tr, trMark } from "./tr.ts";
import {
  channelSampleTick,
  cut,
  inChannel,
  knownSpans,
  mapOf,
  rebased,
  sampleHolding,
  spanned,
  type AnalogChannel,
  type DigitalOverview,
  type RecordingInfo,
  type Source,
} from "./source.ts";

/** A pulse whose edges lie past the data drawn is measured once the pointer rests this long. */
const REST_MS = 150;

/** The reading where one pixel holds several edges, after its edges and its share of time high. */
export const ZOOM_IN = trMark("zoom in to measure");
/** The reading over samples an analog channel's instrument lost. */
export const UNMEASURED = trMark("unmeasured");
/** The reading in a gap of a digital channel's lost edges. */
export const EDGES_LOST = trMark("edges lost");
/** An overlaid row's reading of a trace that holds no value at the pointer. */
export const NONE_READ = "–";
const MEASURING = trMark("measuring…");

export const LEVELS: readonly (string | Marked)[] = [trMark("low"), trMark("high")];

/** A line of a reading as it is shown: one holds a level or a mark in English, to be told by. */
export const saidRead = of;

/** What `readAt` gives, in one line. */
export const saidReads = ([first, second]: readonly string[]): string => (second === undefined ? saidRead(first) : tr("{first} to {second}", { first, second }));

/** Bucket `k`'s level where it holds one throughout, as far as its duty says: 0 or 1, or null for
 * one that holds an edge, changes level, or lies outside the channel's kept span. */
function quietLevel(o: DigitalOverview, k: number): 0 | 1 | null {
  if (o.density[k] !== 0) return null;
  return o.duty[k] === 0 ? 0 : o.duty[k] === 14 ? 1 : null;
}

export type Probed =
  /** An analog value or range, marked at the point read, a level while its pulse is measured, or a
   * request to zoom in. On an overlaid row, a line each trace it shows, in their order, each
   * trace's name and look in `traces`, and a mark on each trace read. */
  | {
      readonly kind: "text";
      readonly row: number;
      readonly lines: readonly (string | Marked)[];
      readonly points?: readonly PointMark[];
      readonly traces?: readonly { readonly name: string; readonly colour: string; readonly dash: readonly number[] | null }[];
    }
  /** A whole pulse, marked on the trace; `on` says which of its figures sit on their spans, and
   * `lost` whether a gap of lost edges bounds it where it has no edge, before it and after it. */
  | {
      readonly kind: "pulse";
      readonly row: number;
      readonly pulse: Pulse;
      readonly figures: PulseFigures;
      readonly mark: PulseMark | null;
      readonly on: { readonly width: boolean; readonly period: boolean };
      readonly lost: { readonly before: boolean; readonly after: boolean };
    };

/**
 * Analog channel `c`'s reading at `tick`, from `tile`, over a column, ticks `t0` to `t1`: a value,
 * or the range the column draws, its least first, and where it is marked: at the column, or on a
 * sample's value on the sample itself, where the line through the samples runs. Null where the tile
 * holds none.
 */
function analogAt(c: AnalogChannel, tile: Tile, t0: number, t1: number, tick: number): { reads: readonly string[]; tick: number; lo: number; hi: number } | null {
  let at: AnalogAt | null = null;
  if (tile.kind === "samples") at = analogFromSamples(c, tile.data, t0, t1, tick);
  // A pixel that lies in a pause can meet a bucket that holds samples past it.
  else if (tile.kind === "analog-overview" && knownSpans(c, Math.floor(t0), Math.ceil(t1)).length > 0) at = analogFromOverview(tile.data, t0, t1);
  const v = (x: number) => formatValue(x, c.resolution, c.unit, c.significant);
  const middle = (t0 + t1) / 2;
  if (at?.kind === "value") {
    const i = tile.kind === "samples" ? sampleHolding(c, Math.floor(tick)) : null;
    return { reads: [v(at.value)], tick: i === null ? middle : channelSampleTick(c, i), lo: at.value, hi: at.value };
  }
  if (at?.kind !== "range") return null;
  // Ends that read alike to the channel's digits read as one value: the digits can't tell them
  // apart.
  const [lo, hi] = [v(at.min), v(at.max)];
  const mid = (at.min + at.max) / 2;
  return lo === hi ? { reads: [lo], tick: middle, lo: mid, hi: mid } : { reads: [lo, hi], tick: middle, lo: at.min, hi: at.max };
}

/** What track `track`'s channel reads at `tick`, in the pixel from `t0` to `t1`: its level or its
 * value, or the least and greatest the pixel draws. Null where the data drawn holds none, or the
 * pixel holds several edges. */
export function readAt(track: Pick<Track, "channel" | "tile" | "layers">, tick: number, [t0, t1]: readonly [number, number] = [tick, tick]): readonly string[] | null {
  const tile = track.tile;
  if (!tile || tick < tile.start || tick >= tile.end) return null;
  const c = spanned(track.channel, tile.data.listed);
  if (c.kind === "unavailable" || !inChannel(c, tick)) return null;
  if (lostIn(track.channel, track.layers()).some((g) => g.from <= tick && tick < g.to)) return null;
  if (c.kind === "analog") return analogAt(c, tile, t0, t1, tick)?.reads ?? null;
  let level: 0 | 1 | null = null;
  if (tile.kind === "edges") {
    const { edges } = rebased(c, tile.start, tile.data, tick);
    const [lo, hi] = [t0, t1].map((t) => lowerBound(edges.ticks, t));
    // Between two ticks it reads the first of them.
    const over = lowerBound(edges.ticks, Math.floor(tick) + 1);
    if (hi - lo <= 1) level = (over % 2 === 0 ? edges.level : 1 - edges.level) as 0 | 1;
  } else if (tile.kind === "digital-overview") {
    const k = Math.floor((tick - tile.data.start) / tile.data.bucket);
    if (k >= 0 && k < tile.data.density.length) level = quietLevel(tile.data, k);
  }
  return level === null ? null : [level ? "high" : "low"];
}

/** Whether a measured pulse holds `tick`. */
function within(p: Pulse, tick: number): boolean {
  return (p.start == null || p.start.axis <= tick) && (p.end == null || tick < p.end.axis);
}

/** Whether ticks `a` and `b` lie in one pulse, as far as `tile` shows: no edge between them. */
function onePulse(tile: Tile, a: number, b: number): boolean {
  const [lo, hi] = a < b ? [a, b] : [b, a];
  if (lo < tile.start || hi >= tile.end) return false;
  if (tile.kind === "edges") {
    // An edge at tick e starts the level after it: none in (lo, hi].
    const t = tile.data.ticks;
    return lowerBound(t, hi + 1) === lowerBound(t, lo + 1);
  }
  if (tile.kind === "digital-overview") {
    const o = tile.data;
    const k0 = Math.floor((lo - o.start) / o.bucket);
    const k1 = Math.floor((hi - o.start) / o.bucket);
    if (k0 < 0 || k1 >= o.density.length) return false;
    const level = quietLevel(o, k0);
    for (let k = k0; k <= k1; k++) if (level === null || quietLevel(o, k) !== level) return false;
    return true;
  }
  return false;
}

export class Prober {
  /** The mouse or pen over the plot, in the plot's coordinates. */
  pointer: { x: number; y: number } | null = null;
  readonly #plot: Plot;
  readonly #loaded: () => { readonly source: Source; readonly info: RecordingInfo } | null;
  readonly #show: (r: Probed | null) => void;
  readonly #held: () => boolean;
  #timer = 0;
  #abort: AbortController | null = null;
  /** The pulse being measured: it goes on while the pointer moves within it. Once its measurement
   * has failed, it reads its level alone and isn't measured again until the pointer leaves it. */
  #measuring: { source: Source; index: number; tick: number; level: 0 | 1; failed?: boolean } | null = null;
  /** The last pulse measured and the span its channel was known over around it: it reads at once
   * anywhere within both, and not across a gap of lost edges. */
  #measured: { source: Source; index: number; pulse: Pulse; known: Known } | null = null;
  /** What it last read from: a draw that changes none of it leaves the reading be. */
  #from: { x: number; y: number; start: number; end: number; tiles: unknown[] } | null = null;

  /**
   * `show` gets each reading, and null when there is none. While `held` says so, as in a drag, it
   * reads nothing.
   */
  constructor(
    plot: Plot,
    loaded: () => { readonly source: Source; readonly info: RecordingInfo } | null,
    show: (r: Probed | null) => void,
    held: () => boolean = () => false,
  ) {
    this.#plot = plot;
    this.#loaded = loaded;
    this.#show = show;
    this.#held = held;
  }

  /** Reads at the pointer. */
  probe(): void {
    // A measurement under way goes on only while the pointer stays within its pulse.
    let measuring = false;
    try {
      measuring = this.#at();
    } finally {
      if (!measuring) this.#stop();
    }
  }

  /** Reads again when a draw has brought new data or a new view under the pointer. */
  probeIfMoved(): void {
    const p = this.pointer;
    const f = this.#from;
    if (!p || !f) return;
    const row = this.#plot.hit(p.x, p.y);
    const tiles = row.area === "row" ? this.#tiles(row.row) : [];
    if (f.x !== p.x || f.y !== p.y || f.start !== this.#plot.view.start || f.end !== this.#plot.view.end || f.tiles.length !== tiles.length || f.tiles.some((t, k) => t !== tiles[k])) this.probe();
  }

  /** The tiles row `row` reads from: its channel's, or each of an overlaid row's traces'. */
  #tiles(row: number): unknown[] {
    const r = this.#plot.layout?.rows[row];
    return r ? (r.overlay ? r.overlay.traces.map((t) => t.track.tile) : [r.track.tile]) : [];
  }

  hide(): void {
    this.#stop();
    this.#from = null;
    this.#set(null);
  }

  #stop(): void {
    clearTimeout(this.#timer);
    this.#abort?.abort();
    this.#abort = null;
    this.#measuring = null;
  }

  #set(r: Probed | null): void {
    const m = r?.kind === "pulse" ? r.mark : null;
    const o = this.#plot.pulseMark;
    const same = o === m || (o !== null && m !== null && (Object.keys(m) as (keyof PulseMark)[]).every((k) => o[k] === m[k]));
    if (!same) {
      this.#plot.pulseMark = m;
      this.#plot.mark();
    }
    this.#plot.pointMarks = (r?.kind === "text" && r.points) || [];
    this.#show(r);
  }

  /** True while it waits on a measurement of the pulse at the pointer. */
  #at(): boolean {
    const p = this.pointer;
    const l = this.#plot.layout;
    const loaded = this.#loaded();
    const hit = p && l ? this.#plot.hit(p.x, p.y) : null;
    if (!p || !l || !loaded || !hit || hit.area !== "row" || this.#held() || p.x < l.plotLeft || p.x >= l.plotRight) {
      this.#from = null;
      this.#set(null);
      return false;
    }
    const row = hit.row;
    const track = l.rows[row].track;
    const tile = track.tile;
    this.#from = { x: p.x, y: p.y, start: this.#plot.view.start, end: this.#plot.view.end, tiles: this.#tiles(row) };
    const [t0, t1] = this.#plot.pixelAt(p.x);
    const tick = Math.floor(this.#plot.tickAt(p.x));
    const o = l.rows[row].overlay;
    if (o) {
      // Every trace the row shows, in its order: its value or range, or a dash where it holds none.
      const read = o.traces.map((t, k) => {
        const tl = t.track.tile;
        const cc = spanned(t.track.channel, tl?.data.listed);
        if (lostIn(t.track.channel, t.track.layers()).some((g) => g.from <= tick && tick < g.to)) return { line: UNMEASURED, point: null };
        if (!tl || tick < tl.start || tick >= tl.end || cc.kind !== "analog") return { line: NONE_READ, point: null };
        if (!inChannel(cc, tick)) return { line: NONE_READ, point: null };
        const at = analogAt(cc, tl, t0, t1, tick);
        return at ? { line: saidReads(at.reads), point: { row, tick: at.tick, lo: at.lo, hi: at.hi, trace: k } } : { line: NONE_READ, point: null };
      });
      this.#set({
        kind: "text",
        row,
        lines: read.map((r) => r.line),
        points: read.flatMap((r) => (r.point ? [r.point] : [])),
        traces: o.traces.map((t) => ({ name: this.#plot.shownName(t.track.channel), ...this.#plot.traceLook(o.overlay, t.place) })),
      });
      return false;
    }
    // A channel whose list is in pages, as the tile's span sees it.
    const c = spanned(track.channel, tile?.data.listed);
    const text = (lines: (string | Marked)[]) => this.#set({ kind: "text", row, lines });
    // Where the instrument lost what the row would read, it says so, as the row shades it: past the
    // data a tile holds too, where samples were lost before the first or after the last.
    if (c.kind !== "unavailable" && lostIn(track.channel, track.layers()).some((g) => g.from <= tick && tick < g.to)) {
      text([c.kind === "analog" ? UNMEASURED : EDGES_LOST]);
      return false;
    }
    if (!tile || tick < tile.start || tick >= tile.end) {
      this.#set(null);
      return false;
    }
    if (c.kind === "unavailable" || !inChannel(c, tick)) {
      this.#set(null);
      return false;
    }
    if (c.kind === "analog") {
      const at = analogAt(c, tile, t0, t1, tick);
      this.#set(at ? { kind: "text", row, lines: [saidReads(at.reads)], points: [{ row, tick: at.tick, lo: at.lo, hi: at.hi }] } : null);
      return false;
    }
    let pulse: Pulse | null = null;
    const step = mapOf(c).m;
    const span = knownSpan(c, tick);
    if (tile.kind === "edges") {
      const from = rebased(c, tile.start, tile.data, tick);
      const t = tile.data.ticks;
      // Two edges in the pixel, on the pointer's side of any gap: no one pulse is under it.
      const [lo, hi] = [Math.max(Math.ceil(t0), span.start.axis), Math.min(Math.ceil(t1), span.end.axis)];
      if (lowerBound(t, hi) - lowerBound(t, lo) > 1) {
        text([...denseFigures(denseFromEdges(from.edges, c, t0, t1, span), loaded.info.timebase, step), ZOOM_IN]);
        return false;
      }
      // The edges past a gap of lost edges after the tick are another pulse's: the span ends there.
      const e = { level: from.edges.level, ...cut(from.edges, 0, lowerBound(from.edges.ticks, span.end.axis)) };
      pulse = pulseFromEdges(e, c, from.start, Math.min(tile.end, span.end.axis), span, tick);
    } else if (tile.kind === "digital-overview") {
      const o = tile.data;
      const k0 = Math.max(0, Math.floor((t0 - o.start) / o.bucket));
      const k1 = Math.min(o.density.length, Math.ceil((t1 - o.start) / o.bucket));
      const level = k0 < k1 ? quietLevel(o, k0) : null;
      let quiet = level !== null;
      for (let k = k0 + 1; k < k1 && quiet; k++) quiet = quietLevel(o, k) === level;
      if (!quiet) {
        text([...denseFigures(denseFromOverview(o, t0, t1, span, loaded.info.length, step), loaded.info.timebase, step), ZOOM_IN]);
        return false;
      }
      pulse = { level: level!, start: undefined, end: undefined, next: undefined };
    }
    if (!pulse) {
      this.#set(null);
      return false;
    }
    const known = this.#measured;
    if (
      !complete(pulse) &&
      known?.source === loaded.source &&
      known.index === track.index &&
      within(known.pulse, tick) &&
      known.known.start.axis <= tick &&
      tick < known.known.end.axis
    )
      pulse = known.pulse;
    if (complete(pulse)) {
      const figures = pulseFigures(pulse, loaded.info.timebase, span, step);
      const { start, end } = pulse;
      const mark: PulseMark | null =
        start && end
          ? { row, level: pulse.level, start: start.axis, end: end.axis, next: pulse.next?.axis ?? null, width: figures.width, period: figures.period }
          : null;
      const gaps = c.kind === "digital" ? (c.gaps ?? []) : [];
      const lost = {
        before: start === null && gaps.some((g) => g.to === span.start.axis),
        after: end === null && gaps.some((g) => g.from === span.end.axis),
      };
      this.#set({ kind: "pulse", row, pulse, figures, mark, on: mark ? this.#plot.markFits(mark) : { width: false, period: false }, lost });
      return false;
    }
    // A row whose last read failed waits before it reads again, and so does the reading: the level only.
    if (track.failed) {
      text([pulse.level ? "high" : "low"]);
      return false;
    }
    const m = this.#measuring;
    const same = m?.source === loaded.source && m.index === track.index && m.level === pulse.level && onePulse(tile, m.tick, tick);
    if (same && m.failed) {
      text([pulse.level ? "high" : "low"]);
      return true;
    }
    if (!same) {
      this.#stop();
      const asked = pulse;
      const abort = new AbortController();
      this.#abort = abort;
      this.#measuring = { source: loaded.source, index: track.index, tick, level: pulse.level };
      this.#timer = window.setTimeout(() => {
        completePulse(loaded.source.plain ?? loaded.source, track.index, c, asked, tick, span, abort.signal).then(
          (done) => {
            if (abort.signal.aborted) return;
            this.#measuring = null;
            this.#abort = null;
            this.#measured = { source: loaded.source, index: track.index, pulse: done, known: span };
            // Wherever the pointer has moved to since, within the pulse or not.
            this.probe();
          },
          // A measurement that fails reads the level alone: the row's own read reports the trouble.
          () => {
            if (abort.signal.aborted) return;
            this.#abort = null;
            if (this.#measuring) this.#measuring = { ...this.#measuring, failed: true };
            this.probe();
          },
        );
      }, REST_MS);
    }
    text([LEVELS[pulse.level ? 1 : 0], MEASURING]);
    return true;
  }
}

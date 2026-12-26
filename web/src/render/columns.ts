// What each pixel column of a row shows. Column c covers ticks [x0 + c * per, x0 + (c + 1) * per).
// Pure functions, so the drawing rules can be tested without a canvas.

import { gallop, lowerBound } from "../search.ts";
import { countOf } from "./shade.ts";
import type { ValueRange } from "./scale.ts";
import {
  channelIndexAtOrAfter,
  fillRuns,
  indicesAtOrAfter,
  SAMPLES_PER_RUN,
  type AnalogChannel,
  type AnalogOverview,
  type DigitalOverview,
  type Edges,
  type SampleRuns,
  type Samples,
} from "../source.ts";

export const NONE = 0;
export const LOW = 1;
export const HIGH = 2;
/** More than one edge in the column, or the overview says it changes: both levels joined. */
export const BUSY = 3;
export const RISE = 4;
export const FALL = 5;

export interface DigitalColumns {
  readonly state: Uint8Array;
  /** For RISE and FALL, where in the column the edge sits, from 0 to 1. */
  readonly at: Float64Array;
  /**
   * The edges in each column: counted from edges, and from a level's buckets each bucket's
   * `shade.countOf` times the share of the bucket the column covers.
   */
  readonly edges: Float64Array;
  /**
   * The ticks of each column at the high level, of those in `known`: from edges exactly, from a
   * level's buckets each bucket's ticks in the column at its duty's share.
   */
  readonly high: Float64Array;
  /** The ticks of each column whose level is drawn: in the channel's data, and from a level's buckets, in its kept span. */
  readonly known: Float64Array;
}

/** Buckets of `bucket` ticks from `start`, as a level stores them (FORMAT.md, "Overview"). */
export type DigitalLevels = Pick<DigitalOverview, "bucket" | "start" | "density" | "duty">;

/** Column `k`'s share of its known time high, NaN where none is known. */
export function share(cols: DigitalColumns, k: number): number {
  return cols.known[k] > 0 ? cols.high[k] / cols.known[k] : NaN;
}

/** The ticks a column grid covers, clipped to [from, to): columns outside get NONE. */
export interface Grid {
  readonly x0: number;
  readonly per: number;
  readonly count: number;
  /** Where the grid is part of a wider one (`columnsOver`): how many of that one's columns, from
   * `x0`, come before its first. */
  readonly skip?: number;
}

/** The columns of `g` that [from, to) meets, each over the ticks it has in `g`: a piece of a row
 * works through these alone, however wide the row. */
export function columnsOver(g: Grid, from: number, to: number): Grid & { readonly skip: number } {
  const [c0, c1] = columnRange(g, from, to);
  return { x0: g.x0, per: g.per, count: c1 - c0, skip: (g.skip ?? 0) + c0 };
}

function columnRange(g: Grid, from: number, to: number): [number, number] {
  const skip = g.skip ?? 0;
  const c0 = Math.max(0, Math.floor((from - g.x0) / g.per) - skip);
  const c1 = Math.min(g.count, Math.ceil((to - g.x0) / g.per) - skip);
  return [c0, Math.max(c0, c1)];
}

/**
 * Columns from exact edges fetched over [from, to). A column with no edge is flat, one with one
 * edge rises or falls where the edge is, one with more is busy.
 */
export function digitalFromEdges(g: Grid, edges: Edges, from: number, to: number): DigitalColumns {
  const state = new Uint8Array(g.count);
  const at = new Float64Array(g.count);
  const [count, high, known] = [new Float64Array(g.count), new Float64Array(g.count), new Float64Array(g.count)];
  const t = edges.ticks;
  const [c0, c1] = columnRange(g, from, to);
  const skip = g.skip ?? 0;
  const colStart = (c: number) => Math.max(from, g.x0 + (skip + c) * g.per);
  let i = lowerBound(t, colStart(c0));
  let level = edges.level ^ (i & 1);
  for (let c = c0; c < c1; c++) {
    const start = colStart(c);
    const end = Math.min(to, g.x0 + (skip + c + 1) * g.per);
    const j = gallop(t, end, i);
    const n = j - i;
    if (n === 0) state[c] = level ? HIGH : LOW;
    else if (n === 1) {
      state[c] = level ? FALL : RISE;
      at[c] = (t[i] - (g.x0 + (skip + c) * g.per)) / g.per;
    } else state[c] = BUSY;
    // The time high: the falls' ticks less the rises', and the column's end where it ends high
    // less its start where it starts high. The edges alternate, the first falling where the column
    // starts high; whole ticks below 2^53 sum exactly.
    let alternate = 0;
    let k = i;
    for (; k + 1 < j; k += 2) alternate += t[k] - t[k + 1];
    if (k < j) alternate += t[k];
    // `0 - x`, not `-x`: a column with no edge, low, is high +0 ticks, not -0.
    let h = level ? alternate : 0 - alternate;
    if (level) h -= start;
    if (level ^ (n & 1)) h += end;
    count[c] = n;
    high[c] = h;
    known[c] = Math.max(0, end - start);
    level ^= n & 1;
    i = j;
  }
  return { state, at, edges: count, high, known };
}

/**
 * Columns from a level's buckets, whatever their width against a column's. A column any bucket
 * with an edge, or a level between low and high, overlaps is busy, and so is one whose buckets lie
 * at different levels: the level cannot say where the change was. A bucket counts toward a column's edges and time by the share of it
 * the column covers. A column whose buckets all lie outside the kept span draws nothing.
 */
export function digitalFromLevels(g: Grid, ov: DigitalLevels, from: number, to: number): DigitalColumns {
  const state = new Uint8Array(g.count);
  const at = new Float64Array(g.count);
  const [count, high, known] = [new Float64Array(g.count), new Float64Array(g.count), new Float64Array(g.count)];
  const n = ov.density.length;
  const lo = Math.max(from, ov.start);
  const hi = Math.min(to, ov.start + n * ov.bucket);
  const [c0, c1] = columnRange(g, lo, hi);
  const skip = g.skip ?? 0;
  for (let c = c0; c < c1; c++) {
    const s = Math.max(lo, g.x0 + (skip + c) * g.per);
    const e = Math.min(hi, g.x0 + (skip + c + 1) * g.per);
    const k0 = Math.max(0, Math.floor((s - ov.start) / ov.bucket));
    const k1 = Math.min(n, Math.ceil((e - ov.start) / ov.bucket));
    let edges = 0;
    let h = 0;
    let known1 = 0;
    let busy = false;
    // The first known bucket's level, where none has an edge: 1 high, 0 low, -1 none known.
    let level = -1;
    for (let k = k0; k < k1; k++) {
      const b0 = ov.start + k * ov.bucket;
      const ticks = Math.max(0, Math.min(e, b0 + ov.bucket) - Math.max(s, b0));
      // A bucket past the duties reads as outside the kept span.
      const density = ov.density[k];
      const duty = ov.duty[k] ?? 15;
      edges += (ticks / ov.bucket) * countOf(density);
      busy ||= density > 0 || (duty >= 1 && duty <= 13);
      if (duty <= 14) {
        known1 += ticks;
        h += (ticks * duty) / 14;
        // Wholly high, or wholly low: a level differing from the one before is a change with no
        // edge, a gap's end on the buckets' boundary.
        const now = duty === 14 ? 1 : 0;
        if (level < 0) level = now;
        else busy ||= level !== now;
      }
    }
    state[c] = busy ? BUSY : level < 0 ? NONE : level ? HIGH : LOW;
    count[c] = edges;
    high[c] = h;
    known[c] = known1;
  }
  return { state, at, edges: count, high, known };
}

export interface AnalogColumns {
  /**
   * The smallest and largest value a column's trace passes through. A column with none holds
   * +Infinity and -Infinity, as an empty overview bucket does.
   */
  readonly min: Float64Array;
  readonly max: Float64Array;
}

function emptyColumns(count: number): AnalogColumns {
  return { min: new Float64Array(count).fill(Infinity), max: new Float64Array(count).fill(-Infinity) };
}

/** Joins neighbouring columns: the trace passes through the gap between their ranges. */
function connect({ min, max }: AnalogColumns): void {
  for (let c = 1; c < min.length; c++) {
    if (min[c] > max[c] || min[c - 1] > max[c - 1]) continue;
    if (max[c - 1] < min[c]) min[c] = max[c - 1];
    else if (min[c - 1] > max[c]) max[c] = min[c - 1];
  }
}

const RUN = SAMPLES_PER_RUN;

// The runs of a tile whose source sent none, kept while the tile lives, so a redraw reads a
// column's whole runs rather than every sample in them. A draw builds only the runs it reads, so
// a tile's first draw pays for the view alone. A run's min is NaN until the run is built; no built
// run's is, since NaN samples are left out.
const tileRuns = new WeakMap<Samples, SampleRuns>();

/** The tile's runs, with runs [r0, r1) built. */
function runsOf(s: Samples, r0: number, r1: number): SampleRuns {
  if (s.runs) return s.runs;
  let runs = tileRuns.get(s);
  if (!runs) {
    const n = Math.floor(s.values.length / RUN);
    runs = { min: new Float64Array(n).fill(NaN), max: new Float64Array(n) };
    tileRuns.set(s, runs);
  }
  let r = r0;
  while (r < r1) {
    if (!Number.isNaN(runs.min[r])) {
      r++;
      continue;
    }
    let end = r + 1;
    while (end < r1 && Number.isNaN(runs.min[end])) end++;
    fillRuns(s.values, runs.min, runs.max, r, end);
    r = end;
  }
  return runs;
}

/** Where an analog channel's samples sit: its first, period, phase, count and breaks, and the
 * mapping that puts them on the axis. */
export type Runs = Pick<AnalogChannel, "first" | "period" | "phase" | "count" | "breaks" | "map">;

/** The tile's own index of a channel index, held to the tile. */
const inTile = (s: Samples, i: number): number => Math.max(0, Math.min(i, s.first + s.values.length) - s.first);

/** The tile's own index of its first sample at or after `tick`. */
function tileIndex(s: Samples, runs: Runs, tick: number): number {
  return inTile(s, channelIndexAtOrAfter(runs, tick));
}

// The columns a tile was last reduced to, before `connect`, kept while the tile lives: column `c`
// is of its samples `ends[c]` to `ends[c + 1]`. A pan moves most columns onto the samples another
// had; where rounding puts a sample in the next column instead, that one is reduced again.
const tileColumns = new WeakMap<Samples, AnalogColumns & { readonly ends: Int32Array }>();

/** Each column's range from the samples in it. For several samples a column. */
export function analogFromSamples(
  g: Grid,
  s: Samples,
  channel: Runs,
  from: number,
  to: number,
): AnalogColumns {
  const cols = emptyColumns(g.count);
  const { min, max } = cols;
  const v = s.values;
  const [c0, c1] = columnRange(g, from, to);
  // The columns' ends rise, so one search carries on through them.
  const next = indicesAtOrAfter(channel);
  const at = (tick: number) => inTile(s, next(tick));
  const skip = g.skip ?? 0;
  let i = at(Math.max(from, g.x0 + (skip + c0) * g.per));
  const last = tileColumns.get(s);
  const ends = new Int32Array(c1 - c0 + 1);
  ends[0] = i;
  let p = 0;
  const runs = runsOf(s, Math.ceil(i / RUN), Math.floor(tileIndex(s, channel, Math.min(to, g.x0 + (skip + c1) * g.per)) / RUN));
  for (let c = c0; c < c1; c++) {
    const j = Math.max(i, at(Math.min(to, g.x0 + (skip + c + 1) * g.per)));
    ends[c - c0 + 1] = j;
    while (last && last.ends[p] < i) p++;
    if (last && last.ends[p] === i && last.ends[p + 1] === j) {
      min[c] = last.min[p];
      max[c] = last.max[p];
      i = j;
      continue;
    }
    // NaN samples are left out, as the overview leaves them out.
    let lo = Infinity;
    let hi = -Infinity;
    let k = i;
    const r0 = Math.ceil(i / RUN);
    const r1 = Math.floor(j / RUN);
    if (r0 < r1) {
      for (; k < r0 * RUN; k++) {
        if (v[k] < lo) lo = v[k];
        if (v[k] > hi) hi = v[k];
      }
      for (let r = r0; r < r1; r++) {
        if (runs.min[r] < lo) lo = runs.min[r];
        if (runs.max[r] > hi) hi = runs.max[r];
      }
      k = r1 * RUN;
    }
    for (; k < j; k++) {
      if (v[k] < lo) lo = v[k];
      if (v[k] > hi) hi = v[k];
    }
    min[c] = lo;
    max[c] = hi;
    i = j;
  }
  tileColumns.set(s, { ends, min: min.slice(c0, c1), max: max.slice(c0, c1) });
  connect(cols);
  return cols;
}

/**
 * The samples a line through a tile's samples draws over a grid, `[k0, k1)` in the tile's own
 * indices: those in [from, to) that lie within `pad` ticks of the grid, and out to one that is not
 * NaN past each side, so the line leaves the grid on both.
 */
export function lineSamples(g: Grid, s: Samples, channel: Runs, from: number, to: number, pad: number): [number, number] {
  const v = s.values;
  const at = (tick: number) => tileIndex(s, channel, tick);
  const skip = g.skip ?? 0;
  const lo = at(from);
  const hi = at(to);
  if (hi <= lo) return [lo, lo];
  let k0 = Math.min(Math.max(lo, at(g.x0 + skip * g.per - pad) - 1), hi - 1);
  while (k0 > lo && Number.isNaN(v[k0])) k0--;
  let k1 = Math.max(Math.min(hi, at(g.x0 + (skip + g.count) * g.per + pad) + 1), lo + 1);
  while (k1 < hi && Number.isNaN(v[k1 - 1])) k1++;
  return [k0, k1];
}

/**
 * The runs of samples a line through them draws, `[from, to)` by their places among `values`:
 * a segment joins a sample to the one before where it follows it in its run (`joined`, which
 * `null` says of every sample) and neither is NaN. A run of one is a sample joined to neither
 * neighbour, which draws alone, as a dot. A NaN sample is in no run. `k0` to `k1` are the places
 * read; the first has none before it.
 */
export function lineRuns(values: ArrayLike<number>, joined: ArrayLike<boolean> | null, k0 = 0, k1 = values.length): [number, number][] {
  const out: [number, number][] = [];
  for (let k = k0; k < k1; k++) {
    if (Number.isNaN(values[k])) continue;
    const last = out[out.length - 1];
    // The last run ends at this sample only where the one before is in it, not NaN.
    if (last && last[1] === k && (joined === null || joined[k])) last[1] = k + 1;
    else out.push([k, k + 1]);
  }
  return out;
}

/**
 * The values a line through `points` draws over `from` to `to`, both included, each as its least
 * and greatest: for each segment `lineRuns` draws that meets them, its values over the part of it
 * inside, and for each sample that draws alone there, its value. A point is its place along the
 * time axis, in any unit that rises with time, its value and whether it follows the one before.
 */
export function lineValues(points: readonly (readonly [number, number, boolean])[], from: number, to: number): [number, number][] {
  const out: [number, number][] = [];
  const runs = lineRuns(
    points.map((p) => p[1]),
    points.map((p) => p[2]),
  );
  for (const [a, b] of runs) {
    if (b - a === 1) {
      const [x, v] = points[a];
      if (from <= x && x <= to) out.push([v, v]);
      continue;
    }
    for (let k = a + 1; k < b; k++) {
      const [x0, v0] = points[k - 1];
      const [x1, v1] = points[k];
      if (x0 > to || x1 < from) continue;
      // Two points at one place: the segment is upright, its values all drawn there.
      const at = (x: number) => v0 + ((v1 - v0) * (x - x0)) / (x1 - x0);
      const [p, q] = x1 > x0 ? [at(Math.max(from, x0)), at(Math.min(to, x1))] : [v0, v1];
      out.push([Math.min(p, q), Math.max(p, q)]);
    }
  }
  return out;
}

/** The least and greatest value a line through `points`, as `lineValues` takes them, draws over
 * `from` to `to`, both included: the samples there, and where a segment crosses either end, its
 * value there. Null where it draws nothing there. What a fit to a window takes of its samples. */
export function lineFit(points: Iterable<readonly [number, number, boolean]>, from: number, to: number): ValueRange | null {
  const fit = new LineFit(from, to);
  for (const [x, v, joined] of points) fit.add(x, v, joined);
  return fit.range();
}

/** `lineFit`, its points given one at a time, so a drawing takes it as it goes. */
export class LineFit {
  lo = Infinity;
  hi = -Infinity;
  readonly from: number;
  readonly to: number;
  #x = NaN;
  #v = NaN;
  constructor(from: number, to: number) {
    [this.from, this.to] = [from, to];
  }

  add(x: number, v: number, joined: boolean): void {
    if (Number.isNaN(v)) {
      this.#v = NaN;
      return;
    }
    if (this.from <= x && x <= this.to) this.#widen(v);
    // The sample before is NaN where there is none to join.
    if (joined && !Number.isNaN(this.#v)) {
      const [x0, v0] = [this.#x, this.#v];
      if (x0 < this.from && this.from < x) this.#widen(v0 + ((v - v0) * (this.from - x0)) / (x - x0));
      if (x0 < this.to && this.to < x) this.#widen(v0 + ((v - v0) * (this.to - x0)) / (x - x0));
    }
    [this.#x, this.#v] = [x, v];
  }

  range(): ValueRange | null {
    return this.lo <= this.hi ? { lo: this.lo, hi: this.hi } : null;
  }

  #widen(v: number): void {
    if (v < this.lo) this.lo = v;
    if (v > this.hi) this.hi = v;
  }
}

/** Each column's range from the overview buckets that overlap it. */
export function analogFromOverview(g: Grid, ov: AnalogOverview, from: number, to: number): AnalogColumns {
  const cols = emptyColumns(g.count);
  const { min, max } = cols;
  const n = ov.min.length;
  const lo = Math.max(from, ov.start);
  const hi = Math.min(to, ov.start + n * ov.bucket);
  const [c0, c1] = columnRange(g, lo, hi);
  const skip = g.skip ?? 0;
  for (let c = c0; c < c1; c++) {
    const s = Math.max(lo, g.x0 + (skip + c) * g.per);
    const e = Math.min(hi, g.x0 + (skip + c + 1) * g.per);
    const k0 = Math.max(0, Math.floor((s - ov.start) / ov.bucket));
    const k1 = Math.min(n, Math.ceil((e - ov.start) / ov.bucket));
    for (let k = k0; k < k1; k++) {
      if (ov.min[k] < min[c]) min[c] = ov.min[k];
      if (ov.max[k] > max[c]) max[c] = ov.max[k];
    }
  }
  connect(cols);
  return cols;
}

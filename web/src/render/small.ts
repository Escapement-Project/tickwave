// The small traces a list draws beside its rows.

import type { TraceStretch } from "../decode/protocol.ts";
import type { Palette } from "../palette.ts";
import type { Channel, RecordingInfo, Source } from "../source.ts";
import { canvasRatio } from "./canvas.ts";
import { drawTrace, type TraceFrame } from "./row-trace.ts";
import { rounded, type Rounded } from "./scale.ts";
import { Track } from "./track.ts";

/** The rows that settle how far a list's traces reach. */
const ROWS = 100;
/** How many times as long as a typical item a trace is, and how much of that lies before the item. */
const LONG = 16;
const BEFORE = 3;
/** A list of instants shows this share of the recording around each. */
const INSTANT = 200;

/** How far the small traces of a list reach whose items last `lengths`, in the order of its rows, 0
 * for an instant and null where the end isn't known, in a recording `whole` ticks long: as
 * crates/present's `Stretch::of` settles it for a decoder's. */
export function stretchOf(lengths: readonly (number | null)[], whole: number): TraceStretch {
  const known = lengths.slice(0, ROWS).filter((l) => l !== null).sort((a, b) => a - b);
  const typical = known[Math.floor(known.length / 2)] ?? 0;
  const length = Math.max(LONG, typical > 0 ? Math.min(typical * LONG, Math.max(whole, typical * 2)) : Math.floor(whole / INSTANT));
  return [Math.floor(length / LONG) * BEFORE, length];
}

/** The most edges or samples one trace reads: past it a coarser level draws. */
const READS = 2 ** 16;
/** The traces kept that aren't in sight. */
const KEPT = 256;
/** How much of the band's padding, which a plot's rows have, a small trace goes without. */
const SPARE = 3;

/** The recording the traces are of. */
export interface Recorded {
  readonly source: Source;
  readonly info: RecordingInfo;
}

/** A row in sight: what its trace is of, and where it is drawn. */
export interface SmallRow {
  readonly key: string;
  readonly start: number;
  readonly end: number;
  readonly canvas: HTMLCanvasElement;
}

export interface SmallHost {
  /** A trace came: the rows are to be shown again. */
  changed(): void;
  fail(e: unknown): void;
}

/** One channel around each row of a list, over one stretch of time and on one scale, so the rows can
 * be compared under one another. Only the rows shown are read, all of them in one task, which the
 * source reads together. */
export class SmallTraces {
  readonly #host: SmallHost;
  #of: Recorded | null = null;
  #index = -1;
  /** The channel's coarsest tile, for the scale. */
  #whole: Track | null = null;
  /** The rows' traces, the latest shown last. */
  readonly #tracks = new Map<string, Track>();
  /** What each canvas shows. */
  readonly #painted = new WeakMap<HTMLCanvasElement, readonly unknown[]>();

  constructor(host: SmallHost) {
    this.#host = host;
  }

  /** Draws channel `index` of `of` from here on, or nothing. */
  take(of: Recorded | null, index: number): void {
    if (of?.source === this.#of?.source && of?.info === this.#of?.info && index === this.#index) return;
    this.clear();
    this.#whole?.rest();
    [this.#of, this.#index, this.#whole] = [of, index, null];
    if (this.#channel?.kind !== "analog") return;
    this.#whole = this.#track();
    this.#whole.begin();
  }

  /** Lets the rows' traces go: their keys stand for others now. */
  clear(): void {
    for (const t of this.#tracks.values()) t.rest();
    this.#tracks.clear();
  }

  get #channel(): Channel | null {
    return this.#of?.info.channels[this.#index] ?? null;
  }

  #track(): Track {
    const { source, info } = this.#of!;
    return new Track(source, this.#index, info.channels[this.#index], () => this.#host.changed(), (e) => this.#host.fail(e));
  }

  /** The scale every trace is drawn on; null for a digital channel, and until it is known. */
  get scale(): Rounded | null {
    const c = this.#channel;
    const whole = this.#whole?.wholeRange();
    return whole && c?.kind === "analog" ? rounded(whole, c.resolution) : null;
  }

  /** Reads and draws the rows in sight, `width` by `height` CSS pixels each, what they are of from
   * `stretch` on. A row out of sight stops reading. */
  show(rows: readonly SmallRow[], [before, length]: TraceStretch, width: number, height: number, palette: Palette): void {
    const c = this.#channel;
    if (!c || c.kind === "unavailable" || width < 1) return;
    const dpr = canvasRatio(width, height);
    const seen = new Set(rows.map((r) => r.key));
    for (const [key, t] of this.#tracks) {
      if (seen.has(key) || (!t.busy && this.#tracks.size <= KEPT)) continue;
      t.rest();
      this.#tracks.delete(key);
    }
    const scale = this.scale;
    for (const row of rows) {
      const t = this.#tracks.get(row.key) ?? this.#track();
      this.#tracks.delete(row.key);
      this.#tracks.set(row.key, t);
      const view = { start: row.start - before, end: row.start - before + length };
      const columns = Math.max(1, Math.round(width * dpr));
      t.need(view.start, view.end, length / columns, READS);
      const state = [t, t.tile, scale?.lo, scale?.hi, width, height, dpr, palette, row.start, row.end, before, length];
      const was = this.#painted.get(row.canvas);
      if (was && state.every((s, i) => s === was[i])) continue;
      this.#painted.set(row.canvas, state);
      this.#paint(row, t, { view, columns, width, height, dpr, palette, scale });
    }
  }

  #paint(row: SmallRow, t: Track, on: { view: TraceFrame["view"]; columns: number; width: number; height: number; dpr: number; palette: Palette; scale: Rounded | null }): void {
    const { view, columns, width, height, dpr, palette } = on;
    const { canvas } = row;
    canvas.width = columns;
    canvas.height = Math.round(height * dpr);
    const ctx = canvas.getContext("2d")!;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    const per = (view.end - view.start) / width;
    const x = (row.start - view.start) / per;
    ctx.fillStyle = palette.wash;
    ctx.fillRect(x, 0, Math.max(2, Math.min(width, (row.end - view.start) / per) - x), height);
    if (!t.tile || (t.channel.kind === "analog" && !on.scale)) return;
    const frame: TraceFrame = {
      ctx, palette, dpr, view, plotLeft: 0, plotRight: width, timebase: this.#of!.info.timebase,
      stretches: (_, px0, px1) => [{ px0, px1, colour: palette.trace, weight: palette.lineWeight, dash: null, alpha: 1 }],
      painted: () => false,
    };
    const grid = { x0: view.start, per: (view.end - view.start) / columns, count: columns };
    drawTrace(frame, { top: -SPARE, height: height + 2 * SPARE }, t, { range: on.scale ?? undefined, look: null, grid, revealX: Infinity });
  }

  /** What the channel reads where row `key`'s item starts, as `read` has it from the row's trace;
   * null until that is here. */
  at<T>(key: string, read: (t: Track) => T): T | null {
    const t = this.#tracks.get(key);
    return t?.tile ? read(t) : null;
  }
}

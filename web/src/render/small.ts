// The small traces a list draws beside its rows.

import type { TraceStretch } from "../decode/protocol.ts";
import type { Palette } from "../palette.ts";
import type { Channel, RecordingInfo, Source } from "../source.ts";
import { canvasRatio } from "./canvas.ts";
import { drawTrace, PADDING, type TraceFrame } from "./row-trace.ts";
import { rounded, type Rounded, type ValueRange } from "./scale.ts";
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
  /** Its trace is of a stretch of the recording, with no item in it to mark. */
  readonly plain?: boolean;
  /** Values of an analog channel to draw a dashed line at. */
  readonly levels?: readonly number[];
}

export interface SmallHost {
  /** A trace came: the rows are to be shown again. */
  changed(): void;
  fail(e: unknown): void;
}

/** Draws a dashed line at each of `levels`, where drawTrace has that value in a small trace. */
function drawLevels(ctx: CanvasRenderingContext2D, levels: readonly number[], { lo, hi }: Rounded, width: number, height: number, palette: Palette): void {
  const edge = PADDING - SPARE;
  ctx.strokeStyle = palette.ink2;
  ctx.lineWidth = 1;
  ctx.setLineDash([4, 3]);
  ctx.beginPath();
  for (const v of levels) {
    const y = Math.floor(height - edge - ((v - lo) / (hi - lo)) * (height - 2 * edge)) + 0.5;
    ctx.moveTo(0, y);
    ctx.lineTo(width, y);
  }
  ctx.stroke();
}

/** One channel around each row of a list, or several under one another, over one stretch of time
 * and on one scale, so the rows can be compared under one another. Only the rows shown are read,
 * all of them in one task, which the source reads together. */
export class SmallTraces {
  readonly #host: SmallHost;
  #of: Recorded | null = null;
  #indices: readonly number[] = [];
  /** The channel's coarsest tile, for the scale. */
  #whole: Track | null = null;
  /** The rows' traces, one a channel, the latest shown last. */
  readonly #tracks = new Map<string, readonly Track[]>();
  /** What each canvas shows. */
  readonly #painted = new WeakMap<HTMLCanvasElement, readonly unknown[]>();

  constructor(host: SmallHost) {
    this.#host = host;
  }

  /** Draws channels `indices` of `of` from here on, or nothing: an analog one by itself. */
  take(of: Recorded | null, indices: readonly number[]): void {
    if (of?.source === this.#of?.source && of?.info === this.#of?.info && indices.join() === this.#indices.join()) return;
    this.clear();
    this.#whole?.rest();
    [this.#of, this.#indices, this.#whole] = [of, indices, null];
    if (this.#channel?.kind !== "analog") return;
    this.#whole = this.#track(indices[0]);
    this.#whole.begin();
  }

  /** Lets the rows' traces go: their keys stand for others now. */
  clear(): void {
    for (const lanes of this.#tracks.values()) for (const t of lanes) t.rest();
    this.#tracks.clear();
  }

  get #channel(): Channel | null {
    return this.#of?.info.channels[this.#indices[0]] ?? null;
  }

  #track(index: number): Track {
    const { source, info } = this.#of!;
    return new Track(source, index, info.channels[index], () => this.#host.changed(), (e) => this.#host.fail(e));
  }

  /** The least and greatest of an analog channel; null for a digital one, and until it is known. */
  get reach(): ValueRange | null {
    return this.#channel?.kind === "analog" ? (this.#whole?.wholeRange() ?? null) : null;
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
    for (const [key, lanes] of this.#tracks) {
      if (seen.has(key) || (!lanes.some((t) => t.busy) && this.#tracks.size <= KEPT)) continue;
      for (const t of lanes) t.rest();
      this.#tracks.delete(key);
    }
    const scale = this.scale;
    for (const row of rows) {
      const lanes = this.#tracks.get(row.key) ?? this.#indices.map((i) => this.#track(i));
      this.#tracks.delete(row.key);
      this.#tracks.set(row.key, lanes);
      const view = { start: row.start - before, end: row.start - before + length };
      const columns = Math.max(1, Math.round(width * dpr));
      for (const t of lanes) t.need(view.start, view.end, length / columns, READS);
      const state = [lanes, ...lanes.map((t) => t.tile), scale?.lo, scale?.hi, width, height, dpr, palette, row.start, row.end, before, length, row.levels?.join()];
      const was = this.#painted.get(row.canvas);
      if (was && state.every((s, i) => s === was[i])) continue;
      this.#painted.set(row.canvas, state);
      this.#paint(row, lanes, { view, columns, width, height, dpr, palette, scale });
    }
  }

  #paint(row: SmallRow, lanes: readonly Track[], on: { view: TraceFrame["view"]; columns: number; width: number; height: number; dpr: number; palette: Palette; scale: Rounded | null }): void {
    const { view, columns, width, height, dpr, palette } = on;
    const { canvas } = row;
    canvas.width = columns;
    canvas.height = Math.round(height * dpr);
    const ctx = canvas.getContext("2d")!;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    const per = (view.end - view.start) / width;
    const x = (row.start - view.start) / per;
    ctx.fillStyle = palette.wash;
    if (!row.plain) ctx.fillRect(x, 0, Math.max(2, Math.min(width, (row.end - view.start) / per) - x), height);
    const frame: TraceFrame = {
      ctx, palette, dpr, view, plotLeft: 0, plotRight: width, timebase: this.#of!.info.timebase,
      stretches: (_, px0, px1) => [{ px0, px1, colour: palette.trace, weight: palette.lineWeight, dash: null, alpha: 1 }],
      painted: () => false,
    };
    const grid = { x0: view.start, per: (view.end - view.start) / columns, count: columns };
    const lane = height / lanes.length;
    lanes.forEach((t, i) => {
      if (!t.tile || (t.channel.kind === "analog" && !on.scale)) return;
      drawTrace(frame, { top: i * lane - SPARE, height: lane + 2 * SPARE }, t, { range: on.scale ?? undefined, look: null, grid, revealX: Infinity });
    });
    if (on.scale && row.levels) drawLevels(ctx, row.levels, on.scale, width, height, palette);
  }

  /** What the channel reads where row `key`'s item starts, as `read` has it from the row's trace;
   * null until that is here. */
  at<T>(key: string, read: (t: Track) => T): T | null {
    const t = this.#tracks.get(key)?.[0];
    return t?.tile ? read(t) : null;
  }
}

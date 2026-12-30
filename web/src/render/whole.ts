// The whole recording over a view's plot, as wide as it: how much happens on its digital channels,
// as upright lines from the foot, its first analog channel as a line over them, the marks along its
// edges, and the piece the view shows, raised and drawn out to the plot's ends. The strip's element
// (elements/strip.ts) has the canvas.

import type { Palette } from "../palette.ts";
import { gallop, lowerBound } from "../search.ts";
import { axisPeriod, knownSpans, sampleTicks, spanned, type AnalogChannel } from "../source.ts";
import type { Window } from "../trail.ts";
import { analogFromOverview, analogFromSamples, digitalFromLevels, lineRuns, lineSamples, type Grid } from "./columns.ts";
import type { ValueRange } from "./scale.ts";
import type { AnalogTile, DigitalTile } from "./track.ts";

/** From one digital column to the next, and how wide each is drawn, CSS px. */
const PITCH = 2;
const COLUMN = 1.4;
/** The room under the digital columns, which the errors' marks have, and over the analog line. */
const EDGE = 7;
/** The least the window's piece is wide. */
export const LEAST = 10;
/** The least a piece is wide with grips drawn at its ends. */
const GRIPPED = 40;
const RADIUS = 4;

/** `whole` cut into `count` columns. */
const gridOf = (whole: Window, count: number): Grid => ({ x0: whole.start, per: (whole.end - whole.start) / count, count });

/** How tall each of `count` digital columns stands, from 0 to 1: the logarithm of its edges on every
 * channel, whose tiles are `channels`, against the busiest column's. */
export function heights(channels: readonly DigitalTile[], whole: Window, count: number): Float64Array {
  const edges = new Float64Array(count);
  const grid = gridOf(whole, count);
  for (const t of channels) {
    if (t.kind === "digital-overview") digitalFromLevels(grid, t.data, whole.start, whole.end).edges.forEach((n, c) => (edges[c] += n));
    else {
      const { ticks } = t.data;
      let from = lowerBound(ticks, whole.start);
      for (let c = 0; c < count; c++) {
        const to = gallop(ticks, whole.start + (c + 1) * grid.per, from);
        edges[c] += to - from;
        from = to;
      }
    }
  }
  const most = Math.log2(1 + edges.reduce((a, b) => Math.max(a, b), 0));
  return edges.map((n) => (most > 0 ? Math.log2(1 + n) / most : 0));
}

/** An analog channel over the whole strip, and the values it lies between. */
export interface Line {
  readonly channel: AnalogChannel;
  readonly tile: AnalogTile;
  readonly range: ValueRange;
}

/** Draws the recording `w` by `h` CSS px. */
export function drawWhole(ctx: CanvasRenderingContext2D, p: Palette, whole: Window, w: number, h: number, digital: readonly DigitalTile[], analog: Line | null): void {
  const tallest = h * (analog ? 0.42 : 0.62);
  ctx.fillStyle = ctx.strokeStyle = p.ink2;
  ctx.globalAlpha = 0.34;
  heights(digital, whole, Math.max(1, Math.round(w / PITCH))).forEach((tall, c) => {
    // One edge in an hour still shows beside a burst.
    const height = tall > 0 ? Math.max(1, tall * tallest) : 0;
    ctx.fillRect(c * PITCH, h - EDGE - height, COLUMN, height);
  });
  ctx.globalAlpha = 1;
  if (!analog) return;
  const room = digital.length > 0 ? h * 0.46 : h - 2 * EDGE;
  const { lo, hi } = analog.range;
  const y = (v: number) => EDGE + (hi > lo ? 1 - (v - lo) / (hi - lo) : 0.5) * room;
  const { tile } = analog;
  const grid = gridOf(whole, Math.max(1, Math.round(w)));
  const c = spanned(analog.channel, tile.kind === "samples" ? tile.data.listed : undefined) as AnalogChannel;
  ctx.lineWidth = 1.2;
  ctx.beginPath();
  if (tile.kind === "samples" && grid.per < axisPeriod(c)) {
    // Fewer samples than columns: from each to the next, but not across what was lost.
    const { first, values } = tile.data;
    const tickOf = sampleTicks(c);
    for (const [from, to] of knownSpans(c, whole.start, whole.end)) {
      for (const [a, b] of lineRuns(values, null, ...lineSamples(grid, tile.data, c, from, to, 0))) {
        for (let k = a; k < b; k++) {
          const x = (tickOf(first + k) - grid.x0) / grid.per;
          // One alone shows too, a px wide.
          if (k === a) ctx.moveTo(x - 0.5, y(values[k]));
          ctx.lineTo(b - a === 1 ? x + 0.5 : x, y(values[k]));
        }
      }
    }
  } else {
    const { min, max } = tile.kind === "samples" ? analogFromSamples(grid, tile.data, c, whole.start, whole.end) : analogFromOverview(grid, tile.data, whole.start, whole.end);
    for (let k = 0; k < grid.count; k++) {
      if (min[k] > max[k]) continue;
      ctx.moveTo(k + 0.5, y(min[k]) + 0.5);
      ctx.lineTo(k + 0.5, y(max[k]) - 0.5);
    }
  }
  ctx.stroke();
}

/** Where the piece `window` of `whole` stands on a strip `w` wide, no narrower than `LEAST` and
 * inside it: its left and right ends. */
export function pieceOf(window: Window, whole: Window, w: number): readonly [number, number] {
  const at = (t: number) => ((t - whole.start) / (whole.end - whole.start)) * w;
  const [a, b] = [at(window.start), at(window.end)];
  const more = Math.max(0, (LEAST - (b - a)) / 2);
  const left = Math.min(Math.max(0, a - more), w - LEAST);
  return [left, Math.min(Math.max(b + more, left + LEAST), w)];
}

/** Draws the piece from `left` to `right` of a strip `w` by `h`, over the recording there: raised,
 * and below the strip, `under` px high, drawn out to its whole width. What lies outside it is under
 * the page's colour. */
export function drawPiece(ctx: CanvasRenderingContext2D, p: Palette, [left, right]: readonly [number, number], w: number, h: number, under: number): void {
  const all = right - left > w - 2;
  const [a, b, foot] = [h + under * 0.4, h + under * 0.6, h + under];
  ctx.beginPath();
  ctx.rect(0, 0, left, h);
  ctx.rect(right, 0, w - right, h);
  if (!all) {
    ctx.moveTo(left, h);
    ctx.bezierCurveTo(left, b, 0, a, 0, foot);
    ctx.lineTo(0, h);
    ctx.moveTo(right, h);
    ctx.bezierCurveTo(right, b, w, a, w, foot);
    ctx.lineTo(w, h);
  }
  ctx.fillStyle = p.page;
  ctx.globalAlpha = 0.58;
  ctx.fill();
  ctx.globalAlpha = 1;
  ctx.strokeStyle = p.rule;
  ctx.lineWidth = 1;
  if (!all) {
    ctx.beginPath();
    ctx.moveTo(left + 0.5, h);
    ctx.bezierCurveTo(left + 0.5, b, 0.5, a, 0.5, foot);
    ctx.moveTo(right - 0.5, h);
    ctx.bezierCurveTo(right - 0.5, b, w - 0.5, a, w - 0.5, foot);
    ctx.stroke();
    ctx.strokeStyle = p.ink;
  }
  ctx.lineWidth = 1.5;
  ctx.beginPath();
  ctx.roundRect(left + 0.75, 0.75, right - left - 1.5, h - 1.5, RADIUS);
  ctx.stroke();
  if (right - left < GRIPPED) return;
  ctx.fillStyle = ctx.strokeStyle;
  for (const x of [left + 4, right - 7]) ctx.fillRect(x, (h - 14) / 2, 3, 14);
}

/** What is marked on the strip, in ticks. */
export interface Marks {
  /** Every error found, a list for each decoder, and how far along the recording all of them are:
   * null for all of it. */
  readonly errors: readonly ArrayLike<number>[];
  readonly searched: number | null;
  /** Where the rows of the list open in the shelf start, in order; null while none is. */
  readonly listed: ArrayLike<number> | null;
  /** Where what a persistence view is taken at starts. */
  readonly laid: ArrayLike<number> | null;
  /** Where the item or the note selected starts. */
  readonly picked: number | null;
  readonly cursors: { readonly a: number | null; readonly b: number | null };
  /** Where a merge's recordings are held. */
  readonly pins: readonly number[];
}

/** The columns, a CSS px each, that the ticks of `lists` fall in on a strip `w` wide, each once. */
export function columnsOf(lists: readonly ArrayLike<number>[], whole: Window, w: number): number[] {
  const columns = new Set<number>();
  const per = (whole.end - whole.start) / w;
  for (const ticks of lists)
    for (let i = 0; i < ticks.length; i++) columns.add(Math.min(Math.ceil(w) - 1, Math.max(0, Math.floor((ticks[i] - whole.start) / per))));
  return [...columns];
}

export function drawStripMarks(ctx: CanvasRenderingContext2D, p: Palette, m: Marks, whole: Window, w: number, h: number): void {
  const at = (t: number) => ((t - whole.start) / (whole.end - whole.start)) * w;
  if (m.searched !== null) hatch(ctx, p, Math.max(0, at(m.searched)), w, h);
  ctx.fillStyle = p.faultFill;
  for (const x of columnsOf(m.errors, whole, w)) ctx.fillRect(x - 1, h - 6, 3, 6);
  ctx.fillStyle = p.ink;
  if (m.listed) for (const x of columnsOf([m.listed], whole, w)) ctx.fillRect(x - 1, 0, 3, 6);
  if (m.laid) for (const x of columnsOf([m.laid], whole, w)) ctx.fillRect(x, 0, 1, 6);
  if (m.picked !== null) ctx.fillRect(at(m.picked) - 1.5, 0, 3, 13);
  for (const t of [m.cursors.a, m.cursors.b]) if (t !== null) for (let y = 0; y < h; y += 5) ctx.fillRect(at(t) - 0.5, y, 1, 3);
  for (const t of m.pins) {
    ctx.beginPath();
    ctx.arc(at(t), 4, 4, 0, 2 * Math.PI);
    ctx.fill();
  }
}

/** What isn't searched yet, along the foot from `from`. */
function hatch(ctx: CanvasRenderingContext2D, p: Palette, from: number, w: number, h: number): void {
  if (from >= w) return;
  ctx.save();
  ctx.beginPath();
  ctx.rect(from, h - 6, w - from, 6);
  ctx.clip();
  ctx.strokeStyle = p.rule;
  ctx.lineWidth = 1;
  ctx.beginPath();
  for (let x = Math.floor(from / 5) * 5 - 5; x < w; x += 5) {
    ctx.moveTo(x, h);
    ctx.lineTo(x + 6, h - 6);
  }
  ctx.stroke();
  ctx.restore();
}

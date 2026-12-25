// Which of a file's bytes a view asks for, by the rules the web reader keeps (web/src/wasm/opened.ts
// and web/src/render/track.ts): a window's width either side of the view, from the coarsest level no
// coarser than a pixel column, else from the blocks of edges; the index pages that list them first,
// where they aren't held; and ranges that lie close joined in one request.
// web/scripts/how-it-works.ts holds this to what the reader asks for.

import type { Trace } from "./trace.ts";

/** What a reader asks for first: the file's end. */
export const FIRST_READ = 32 * 1024;
/** Ranges this close share a request. */
export const JOIN = 512;
/** Buckets in an overview block. */
const BLOCK = 4096;

/** A range of the file's bytes, and what it holds: ticks `start` to `end` of a channel. */
export interface Part {
  readonly channel: number;
  readonly kind: "page" | "overview" | "block";
  readonly from: number;
  readonly to: number;
  readonly start: number;
  readonly end: number;
}

/** What a channel's row draws a view from once it has landed. */
export interface Tile {
  /** The level, or null for edges. */
  readonly level: number | null;
  readonly start: number;
  readonly end: number;
  /** The ticks a column it was asked at. */
  readonly asked: number;
}

/** The ticks a view of [from, to) reads: its own width more either side. */
export function reads(from: number, to: number, length: number): [number, number] {
  const width = to - from;
  return [Math.max(0, Math.floor(from - width)), Math.min(length, Math.ceil(to + width))];
}

/** Whether `tile` still serves a view of [from, to) at `per` ticks a column. */
export function serves(tile: Tile, trace: Trace, from: number, to: number, per: number): boolean {
  if (tile.start > Math.max(0, from) || tile.end < Math.min(trace.length, to)) return false;
  if (trace.pick(per) === null) return tile.level === null;
  return tile.level !== null && trace.levels[tile.level].bucket <= per && per <= tile.asked * 4;
}

/** What channel `channel` needs for ticks [lo, hi) at `per` ticks a column: the index pages, then
 * what they place. The strip needs neither: the footer holds it. */
export function needs(trace: Trace, channel: number, lo: number, hi: number, per: number): { pages: Part[]; parts: Part[] } {
  const i = trace.pick(per);
  const { blocks, levels, pages } = trace.head;
  const paged = (list: typeof pages): Part[] => list.map(([at, n]) => ({ channel, kind: "page", from: at, to: at + n, start: 0, end: trace.length }));
  if (i === null) {
    const parts = blocks.flatMap(([start, at, n], k): Part[] => {
      const end = blocks[k + 1]?.[0] ?? trace.length;
      return start < hi && end > lo ? [{ channel, kind: "block", from: at, to: at + n, start, end }] : [];
    });
    return { pages: paged(pages), parts };
  }
  const { shift, rows, pages: listed } = levels[i];
  const span = BLOCK * 2 ** shift;
  const parts = rows.flatMap(([k, alike, at, n]): Part[] => {
    const [start, end] = [k * span, Math.min(trace.length, (k + alike) * span)];
    return start < hi && end > lo ? [{ channel, kind: "overview", from: at, to: at + n, start, end }] : [];
  });
  return { pages: paged(listed), parts };
}

/** The requests that bring `parts`, those close by in one. */
export function requests(parts: readonly Part[]): [number, number][] {
  const out: [number, number][] = [];
  for (const { from, to } of [...parts].sort((a, b) => a.from - b.from)) {
    const last = out[out.length - 1];
    if (last && from - last[1] <= JOIN) last[1] = Math.max(last[1], to);
    else out.push([from, to]);
  }
  return out;
}

/** The bytes `ranges` cover. */
export const size = (ranges: readonly (readonly [number, number])[]): number => ranges.reduce((n, [a, b]) => n + b - a, 0);

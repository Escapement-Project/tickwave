// The shaping editor's rules, apart from the editor: where a drag snaps, what a trim keeps, and how
// far a key moves a grip or a trim bar. testdata/view/shape.json holds them, and the Rust view
// core's `shape` module is held to the same cases.

import { lowerBound } from "./search.ts";

/** A span of ticks, `to` left out. */
export interface Span {
  readonly from: number;
  readonly to: number;
}

/**
 * The least further move, in ticks, that lands an edge of the rows `moving` on an edge of the rows
 * `others` within `reach` ticks; null where none is that near. Each row's edges are ascending, and
 * the rows come in the order they are drawn. An edge of `moving` counts moved `by` ticks more than
 * now, and only where that lands it in `window`; another row's edge counts wherever it lies. Of
 * moves as near, the first found wins.
 */
export function snap(moving: readonly ArrayLike<number>[], others: readonly ArrayLike<number>[], by: number, window: Span, reach: number): number | null {
  let best: number | null = null;
  for (const mine of moving) {
    for (const theirs of others) {
      for (let i = 0; i < mine.length; i++) {
        const at = mine[i] + by;
        if (at < window.from || at >= window.to) continue;
        const k = lowerBound(theirs, at);
        for (const j of [k - 1, k]) {
          if (j < 0 || j >= theirs.length) continue;
          const d = theirs[j] - at;
          if (Math.abs(d) <= reach && (best === null || Math.abs(d) < Math.abs(best))) best = d;
        }
      }
    }
  }
  return best;
}

/** `keep` held inside a channel's data `data` and a tick long at least; null where that keeps all
 * of it. Whole ticks. */
export function heldKeep(keep: Span, data: Span): Span | null {
  const from = Math.min(Math.max(keep.from, data.from), data.to - 1);
  const to = Math.max(Math.min(keep.to, data.to), from + 1);
  return from <= data.from && to >= data.to ? null : { from, to };
}

/** How far a key moves a grip or a trim bar at `perPx` ticks a pixel: about a pixel, a tick at
 * least, or ten times that with Shift. */
export function keyStep(perPx: number, shift: boolean): number {
  return Math.max(1, Math.round(perPx)) * (shift ? 10 : 1);
}

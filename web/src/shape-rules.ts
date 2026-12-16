// The shaping editor's rules, apart from the editor: where a drag snaps, what a trim keeps, how
// far a key moves a grip or a trim bar, where a channel's own move lands, and what a grip says of
// the move it makes. testdata/view/shape.json holds them, and the Rust view core's `shape` module
// is held to its cases for drags, trims, keys and landings.

import { formatInterval } from "./readouts.ts";
import { lowerBound } from "./search.ts";
import type { Ratio } from "./source.ts";

/** What the record line says while decoders run on a shaped recording with a channel moved: they
 * read the channels where the recording has them. testdata/view/capture.json holds it. */
export const DECODED_UNMOVED = "The decoders read the channels where the capture has them, not as moved. The recording Save writes decodes them as moved.";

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

/** Where a channel's own move of `ticks` lands, its source's tick spanning `step` of the axis's: on
 * the nearest move that is a whole number of the source's ticks and of the axis's, a multiple of
 * `step`'s numerator, a half going later, as Save rounds a move to its source's ticks. A source that
 * ticks with the axis takes every move. */
export function onSourceTicks(ticks: number, step: Ratio): number {
  // `+ 0` makes a -0 from a half earlier rounding to none plain 0.
  return Math.round(ticks / step.num) * step.num + 0;
}

/** How far a key moves a grip or a trim bar at `perPx` ticks a pixel: about a pixel, a tick at
 * least, or ten times that with Shift. A channel's grip moves by whole ticks of its source, whose
 * tick spans `step` of the axis's (`onSourceTicks`), one at least; a trim bar's and a group's step
 * is 1. */
export function keyStep(perPx: number, shift: boolean, step: Ratio = { num: 1, den: 1 }): number {
  const px = Math.max(1, Math.round(perPx));
  return Math.max(step.num, onSourceTicks(px, step)) * (shift ? 10 : 1);
}

/** Where a channel or a recording lies, `moved` ticks from where it was recorded, `step` the ticks
 * one tick of its source spans. */
function movedText(moved: number, timebase: Ratio, step: Ratio): string {
  return moved === 0 ? "where it was recorded" : `${formatInterval(Math.abs(moved), timebase, step)} ${moved > 0 ? "later" : "earlier"} than recorded`;
}

/** A grip's accessible name: a channel's, or where `group`, a recording's on its head band. */
export function gripLabel(name: string, moved: number, timebase: Ratio, step: Ratio, group: boolean): string {
  const where = movedText(moved, timebase, step);
  return group
    ? `Move ${name}, now ${where}. Left and right move all its channels in time, with Shift further.`
    : `Move ${name}, now ${where}. Left and right move it in time, with Shift further; up and down move its row.`;
}

/** What a recording's grip says beside the pointer as it drags: its alignment, in the Merging
 * table's words, and where `snapped`, that it lies on an edge. */
export const alignedBy = (aligned: number, timebase: Ratio, step: Ratio, snapped: boolean) => `Aligned by ${formatInterval(aligned, timebase, step)}${snapped ? ", on an edge" : ""}`;

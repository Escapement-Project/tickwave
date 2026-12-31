// The shaping editor's rules, apart from the editor: where a drag snaps, what a trim keeps, how
// far a key moves a grip or a trim bar, where a channel's own move lands, and what a grip says of
// the move it makes. testdata/view/shape.json holds them, and the Rust view core's `shape` module
// is held to its cases for drags, trims, keys and landings.

import { formatInterval } from "./readouts.ts";
import { lowerBound } from "./search.ts";
import type { Ratio } from "./source.ts";
import { tr } from "./tr.ts";

/** A span of ticks, `to` left out. */
export interface Span {
  readonly from: number;
  readonly to: number;
}

/**
 * The least further move, in ticks, that lands an edge of the rows `moving` on an edge of the rows
 * `others` within `reach` ticks; null where none is that near. An edge of `moving` counts moved `by`
 * ticks more than now (`nearestEdge`).
 */
export function snap(moving: readonly ArrayLike<number>[], others: readonly ArrayLike<number>[], by: number, window: Span, reach: number): number | null {
  const near = nearestEdge(moving, others, (t) => t + by, window, reach);
  return near && near.to - near.edge - by;
}

/** An edge of the rows moved, and the edge of another's that it's near, each with its row's place among them. */
export interface Near {
  readonly edge: number;
  readonly to: number;
  readonly mine: number;
  readonly theirs: number;
}

/**
 * The edge of the rows `moving`, each edge of theirs put where `place` has it, that lies nearest an
 * edge of the rows `others`, within `reach` ticks: where it is now, and the edge it's near. Null
 * where none is that near. Each row's edges are ascending, and the rows come in the order they are
 * drawn. An edge of `moving` counts only where it is put in `window`; another row's counts wherever
 * it lies. Of edges as near, the first found wins.
 */
export function nearestEdge(moving: readonly ArrayLike<number>[], others: readonly ArrayLike<number>[], place: (tick: number) => number, window: Span, reach: number): Near | null {
  let best: Near | null = null;
  let least = Infinity;
  for (const [mine, edges] of moving.entries()) {
    for (const [theirs, ticks] of others.entries()) {
      for (let i = 0; i < edges.length; i++) {
        const at = place(edges[i]);
        if (at < window.from || at >= window.to) continue;
        const k = lowerBound(ticks, at);
        for (const j of [k - 1, k]) {
          if (j < 0 || j >= ticks.length) continue;
          const d = Math.abs(ticks[j] - at);
          if (d <= reach && d < least) [best, least] = [{ edge: edges[i], to: ticks[j], mine, theirs }, d];
        }
      }
    }
  }
  return best;
}

/** Of the edges of the rows `moving` that lie on an edge of the rows `others`, the one in `window`
 * nearest its middle; null where none does. */
export function sharedEdge(moving: readonly ArrayLike<number>[], others: readonly ArrayLike<number>[], window: Span): number | null {
  const middle = (window.from + window.to) / 2;
  let best: number | null = null;
  for (const mine of moving) {
    for (let i = lowerBound(mine, window.from); i < mine.length && mine[i] < window.to; i++) {
      const at = mine[i];
      if (best !== null && Math.abs(at - middle) >= Math.abs(best - middle)) continue;
      if (others.some((theirs) => theirs[lowerBound(theirs, at)] === at)) best = at;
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

/** What a channel keeps, on the axis, as the end `side` of all that is kept goes from `edge` to `to`:
 * in over it, its part is held to it; out, one that stood at it goes with it, and one that was cut
 * shorter stays. Its data holds it (`heldKeep`). */
export function endMoved(side: "start" | "end", keep: Span, edge: number, to: number): Span {
  if (side === "start") return { from: to < edge ? (keep.from <= edge ? Math.min(keep.from, to) : keep.from) : Math.max(keep.from, to), to: keep.to };
  return { from: keep.from, to: to > edge ? (keep.to >= edge ? Math.max(keep.to, to) : keep.to) : Math.min(keep.to, to) };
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
  if (moved === 0) return tr("where it was recorded");
  const time = formatInterval(Math.abs(moved), timebase, step);
  return moved > 0 ? tr("{time} later than recorded", { time }) : tr("{time} earlier than recorded", { time });
}

/** A grip's accessible name: a channel's, or where `group`, a recording's on its head band. */
export function gripLabel(name: string, moved: number, timebase: Ratio, step: Ratio, group: boolean): string {
  const where = movedText(moved, timebase, step);
  return group
    ? tr("Move {name}, now {at}. Left and right move all its channels in time, with Shift further.", { name, at: where })
    : tr("Move {name}, now {at}. Left and right move it in time, with Shift further; up and down move its row.", { name, at: where });
}

/** An edge, by its channel's name in the recording and its tick there. */
export interface EdgeOf {
  readonly channel: string;
  readonly tick: number;
  readonly rises: boolean;
}

/** An edge that a drag put on another's. */
export interface Met {
  readonly moved: EdgeOf;
  readonly onto: EdgeOf;
}

/** Which way an edge goes. */
export const wayOf = (e: EdgeOf) => (e.rises ? "\u2191" : "\u2193");

/** `PGOOD ↑ on nRESET ↑`, each channel as `name` has it. */
export const metSaid = ({ moved, onto }: Met, name: (channel: string) => string) =>
  tr("{label} on {name}", { label: `${name(moved.channel)} ${wayOf(moved)}`, name: `${name(onto.channel)} ${wayOf(onto)}` });

/** What a drag has come to, and after a comma the edges that `met` there. */
export const landed = (to: string, met: string | null) => (met === null ? to : `${to}, ${met}`);

/** What moves an annotation on `channels` that measures `measure`, as a merge has it go
 * (ANNOTATIONS.md, "Merging"): the move of the channel it measures, else its channels' where they all
 * move alike, those of `moves` where it names none. A channel `moves` doesn't have doesn't count. */
export function movedWith(channels: readonly string[], measure: string | undefined, moves: ReadonlyMap<string, number>): number {
  const measured = measure === undefined ? undefined : moves.get(measure);
  if (measured !== undefined) return measured;
  const on = channels.length === 0 ? [...moves.values()] : channels.flatMap((c) => moves.get(c) ?? []);
  return on.length > 0 && on.every((by) => by === on[0]) ? on[0] : 0;
}

/** What a recording's grip says beside the pointer as it drags: its alignment, in the words of its
 * field, and the edges that `met`. */
export const alignedBy = (aligned: number, timebase: Ratio, step: Ratio, met: string | null) => landed(tr("Aligned by {time}", { time: formatInterval(aligned, timebase, step) }), met);

/** The same of a channel's grip: its own move. */
export const movedBy = (moved: number, timebase: Ratio, step: Ratio, met: string | null) => landed(tr("Moved by {time}", { time: formatInterval(moved, timebase, step) }), met);

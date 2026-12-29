// What a view shows, for the page `tickwave open` serves, which tells `tickwave viewing`. The page's
// script and the elements are different modules, so they meet through a registered symbol rather
// than public members.

import type { Analysis } from "../annotations.ts";
import type { Ratio } from "../source.ts";

export const SHOWING: unique symbol = Symbol.for("tickwave-view/showing/1");

/** A span of whole ticks: its start and end. */
export type Ticks = readonly [number, number];
/** Cursors A and B, in whole ticks; null where one isn't placed. */
export type Marks = readonly [number | null, number | null];

/** What a view shows at a moment, its ticks on the recording's axis. */
export interface Showing {
  readonly id: string | null;
  readonly timebase: Ratio;
  /** The ticks a reading keeps to (`readingStep`). */
  readonly step: Ratio;
  readonly window: Ticks;
  readonly selection: Ticks | null;
  readonly item: { readonly citation: string; readonly label: string; readonly start: number; readonly end: number | null } | null;
  readonly cursors: Marks;
  /** The channels with a row, from the top, by their recorded names. */
  readonly channels: readonly string[];
  /** The decoders with the settings they run with, or are to, as `[[decode]]` tables. */
  readonly tables: readonly Analysis[];
  /** Why each decoder that doesn't run was left out, by its id. */
  readonly stopped: Readonly<Record<string, string>>;
  /** The sidecar's `[[decode]]` tables, as the view last read it. */
  readonly sidecar: readonly Analysis[];
  /** The persistence view in the timeline's place: the part of the recording it looks at, null where
   * that isn't known yet, and its window and its marks in ticks from each occurrence. */
  readonly persistence: { readonly id: string; readonly label: string | null; readonly part: Ticks | null; readonly window: Ticks; readonly selection: Ticks | null; readonly cursors: Marks } | null;
}

/** A view that says what it shows: null until the recording is in. */
export interface Shows {
  readonly [SHOWING]?: () => Showing | null;
}

/** `span` in whole ticks, its ends in order. */
export function wholeTicks(span: { readonly start: number; readonly end: number }): Ticks {
  const [a, b] = [Math.round(span.start), Math.round(span.end)];
  return a <= b ? [a, b] : [b, a];
}

/** `cursors` in whole ticks. */
export function wholeMarks({ a, b }: { readonly a: number | null; readonly b: number | null }): Marks {
  const whole = (t: number | null) => (t === null ? null : Math.round(t));
  return [whole(a), whole(b)];
}

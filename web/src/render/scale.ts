// An analog row's value range, whole and as the reader zooms and moves it: the arithmetic, apart
// from the pointer and the canvas.

import { niceStep, placeOf, rational } from "../readouts.ts";

export interface ValueRange {
  readonly lo: number;
  readonly hi: number;
}

/** How far a channel's range may zoom and where it may sit. `whole` is its range unzoomed. */
export interface ScaleLimits {
  readonly whole: ValueRange;
  readonly minSpan: number;
  readonly maxSpan: number;
}

/** In to four steps of the instrument's resolution, where it has one, and out to four times the whole. */
export function scaleLimits(whole: ValueRange, resolution: number | null): ScaleLimits {
  const span = whole.hi - whole.lo;
  const minSpan = resolution !== null && resolution > 0 ? Math.max(4 * resolution, span * 1e-6) : span * 1e-4;
  return { whole, minSpan: Math.min(minSpan, span), maxSpan: 4 * span };
}

/** `r` with its span within the limits, about its middle, and its middle within the whole range. */
export function clampRange(r: ValueRange, lim: ScaleLimits): ValueRange {
  const span = Math.min(lim.maxSpan, Math.max(lim.minSpan, r.hi - r.lo));
  const mid = Math.min(lim.whole.hi, Math.max(lim.whole.lo, (r.lo + r.hi) / 2));
  return { lo: mid - span / 2, hi: mid + span / 2 };
}

/** `r` zoomed by `factor` (above 1 zooms out) about the value `at`, which keeps its place. */
export function zoomRange(r: ValueRange, at: number, factor: number, lim: ScaleLimits): ValueRange {
  const span = Math.min(lim.maxSpan, Math.max(lim.minSpan, (r.hi - r.lo) * factor));
  const f = (at - r.lo) / (r.hi - r.lo);
  return clampRange({ lo: at - f * span, hi: at - f * span + span }, lim);
}

/** `r` moved by `by` in value. */
export function moveRange(r: ValueRange, by: number, lim: ScaleLimits): ValueRange {
  return clampRange({ lo: r.lo + by, hi: r.hi + by }, lim);
}

/** The range that just holds the values from `min` to `max`, or null for none. */
export function fitRange(min: number, max: number, lim: ScaleLimits): ValueRange | null {
  if (!(min <= max)) return null;
  return clampRange({ lo: min, hi: max }, lim);
}

/** An analog row's whole range, its marks at its edges, and the decimal place they carry. */
export interface Rounded {
  readonly lo: number;
  readonly hi: number;
  readonly place: number;
}

/**
 * Values `r`, from its least to its greatest, out to round steps of a quarter of their spread: an
 * analog row's whole range. A step is never finer than `resolution`, so a mark carries no digit the
 * channel doesn't. A range holding no value reads as 0, and one of no width takes its spread from
 * `resolution`, a thousandth of its value or 1e-12, whichever is largest. Null where the spread
 * isn't a finite number.
 */
export function rounded(r: ValueRange, resolution: number | null): Rounded | null {
  const lo = Number.isFinite(r.lo) ? r.lo : 0;
  const hi = Number.isFinite(r.hi) ? Math.max(r.hi, lo) : lo;
  const spread = hi > lo ? hi - lo : Math.max(resolution ?? 0, Math.abs(hi) * 1e-3, 1e-12);
  const nice = niceStep(resolution !== null && resolution > 0 ? Math.max(spread / 4, resolution) : spread / 4);
  if (!nice) return null;
  const { step, place } = nice;
  const low = Math.floor(lo / step) * step;
  return { lo: low, hi: Math.max(Math.ceil(hi / step) * step, low + step), place };
}

/** Where an analog row's scale labels go, and the decimal place they carry. */
export interface Marks {
  readonly top: number;
  readonly bottom: number;
  readonly place: number;
}

/**
 * The highest and lowest multiples of a round step inside `r`, and the decimal place they carry.
 * The step is at most a tenth of the range, so the labels stay near its edges, clear of the
 * channel's name between them, and never finer than `resolution`, so a mark carries no digit the
 * channel doesn't. On so coarse a step the two can meet, one value inside, or none can fall
 * inside: null then, as for a range with no width, which has no height to put a mark at.
 */
export function rangeMarks(r: ValueRange, resolution: number | null): Marks | null {
  if (!(r.hi > r.lo)) return null;
  const tenth = (r.hi - r.lo) / 10;
  const nice = niceStep(resolution !== null && resolution > 0 ? Math.max(tenth, resolution) : tenth);
  if (!nice) return null;
  const { step, place } = nice;
  // 3.6 / 0.2 is 17.999999999999996 in binary: a value on a step counts as on it.
  const top = Math.floor(r.hi / step + 1e-9);
  const bottom = Math.ceil(r.lo / step - 1e-9);
  return top >= bottom ? { top: top * step, bottom: bottom * step, place } : null;
}

/**
 * The decimal place an overlaid trace's own scale labels the ends of its range `r` at, where the
 * reader set or fitted it: a place finer than its marks' (`rangeMarks`), never finer than the
 * leading digit of `resolution`, the channel's own digits. Null for a range with no width.
 */
export function edgePlace(r: ValueRange, resolution: number | null): number | null {
  // Unfloored: where the floor would bind, the resolution's own place is coarser than either.
  const marks = niceStep((r.hi - r.lo) / 10);
  if (!marks) return null;
  if (resolution === null || !(resolution > 0) || !Number.isFinite(resolution)) return marks.place - 1;
  const [n, d] = rational(resolution);
  return Math.max(marks.place - 1, placeOf(n, d));
}

/**
 * Where each of `m`'s marks sits on range `r`: its value, and whether its label goes under its
 * rule, as the top mark's does, or over it, as the bottom mark's. Two distinct marks place two.
 * One where they meet, its label on the side that keeps it inside the range: under its rule in
 * the range's upper half, over it in the lower.
 */
export function markPlaces(r: ValueRange, m: Marks): [number, boolean][] {
  return m.top === m.bottom ? [[m.top, m.top >= (r.lo + r.hi) / 2]] : [[m.top, true], [m.bottom, false]];
}

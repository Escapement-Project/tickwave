// An analog row's value range, whole and as the reader zooms and moves it: the arithmetic, apart
// from the pointer and the canvas.

import { rules } from "../rules.ts";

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

const range = ([lo, hi]: ArrayLike<number> & Iterable<number>): ValueRange => ({ lo, hi });
const flat = (lim: ScaleLimits): Float64Array => Float64Array.of(lim.whole.lo, lim.whole.hi, lim.minSpan, lim.maxSpan);

/** In to four steps of the instrument's resolution, where it has one, and out to four times the whole. */
export function scaleLimits(whole: ValueRange, resolution: number | null): ScaleLimits {
  const [minSpan, maxSpan] = rules().scaleLimits(whole.lo, whole.hi, resolution);
  return { whole, minSpan, maxSpan };
}

/** `r` with its span within the limits, about its middle, and its middle within the whole range. */
export function clampRange(r: ValueRange, lim: ScaleLimits): ValueRange {
  return range(rules().clampRange(r.lo, r.hi, flat(lim)));
}

/** `r` zoomed by `factor` (above 1 zooms out) about the value `at`, which keeps its place. */
export function zoomRange(r: ValueRange, at: number, factor: number, lim: ScaleLimits): ValueRange {
  return range(rules().zoomRange(r.lo, r.hi, at, factor, flat(lim)));
}

/** `r` moved by `by` in value. */
export function moveRange(r: ValueRange, by: number, lim: ScaleLimits): ValueRange {
  return range(rules().moveRange(r.lo, r.hi, by, flat(lim)));
}

/** The range that just holds the values from `min` to `max`, or null for none. */
export function fitRange(min: number, max: number, lim: ScaleLimits): ValueRange | null {
  const fit = rules().fitRange(min, max, flat(lim));
  return fit ? range(fit) : null;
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
  const whole = rules().rounded(r.lo, r.hi, resolution);
  return whole ? { lo: whole[0], hi: whole[1], place: whole[2] } : null;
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
  const marks = rules().rangeMarks(r.lo, r.hi, resolution);
  return marks ? { top: marks[0], bottom: marks[1], place: marks[2] } : null;
}

/**
 * The decimal place an overlaid trace's own scale labels the ends of its range `r` at, where the
 * reader set or fitted it: a place finer than its marks' (`rangeMarks`), never finer than the
 * leading digit of `resolution`, the channel's own digits. Null for a range with no width.
 */
export function edgePlace(r: ValueRange, resolution: number | null): number | null {
  return rules().edgePlace(r.lo, r.hi, resolution) ?? null;
}

/**
 * Where each of `m`'s marks sits on range `r`: its value, and whether its label goes under its
 * rule, as the top mark's does, or over it, as the bottom mark's. Two distinct marks place two.
 * One where they meet, its label on the side that keeps it inside the range: under its rule in
 * the range's upper half, over it in the lower.
 */
export function markPlaces(r: ValueRange, m: Marks): [number, boolean][] {
  const places = rules().markPlaces(r.lo, r.hi, m.top, m.bottom);
  return Array.from({ length: places.length / 2 }, (_, k) => [places[2 * k], places[2 * k + 1] === 1]);
}

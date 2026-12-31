// The two levels that a digital channel is made at from an analog one, as the reader sets them.

import { formatScaled, niceStep, prefixedUnits, rational, roundAt, unitFor, type Unit } from "./readouts.ts";
import type { ValueRange } from "./render/scale.ts";
import type { Thresholds } from "./source.ts";
import { tr } from "./tr.ts";

export type End = keyof Thresholds;

/** A row's scale as the levels on it go: over its values, in steps it can tell apart. */
export interface LevelScale extends ValueRange {
  readonly step: number;
  /** The decimal place its steps read to. */
  readonly place: number;
  /** The unit its levels read in, and those that a unit has. */
  readonly unit: Unit;
  readonly units: readonly Unit[];
}

/** The scale of a row whose values go over `range` in `px` pixels. */
export function levelScale({ lo, hi }: ValueRange, px: number, unit: string): LevelScale {
  // A row's range has a width.
  const { step, place } = niceStep((hi - lo) / px)!;
  const units = prefixedUnits(unit);
  return { lo, hi, step, place, unit: unitFor(roundAt(...rational(Math.max(Math.abs(lo), Math.abs(hi))), place), place, units), units };
}

/** `n` steps, as the decimal it is. */
const steps = (n: number, { step, place }: LevelScale) => Number(`${n * Math.round(step / 10 ** place)}e${place}`);

/** The step at `value`, or the last one towards it that the row shows. */
export function onStep(value: number, s: LevelScale): number {
  const slack = 1e-6;
  const [least, most] = [Math.ceil(s.lo / s.step - slack), Math.floor(s.hi / s.step + slack)];
  return steps(Math.max(least, Math.min(most, Math.round(value / s.step))), s);
}

/** Where `by` steps take `value`: on a step, and no further than the row shows. */
export function stepped(value: number, by: number, s: LevelScale): number {
  const at = value / s.step;
  const near = Math.abs(at - Math.round(at)) < 1e-6 ? Math.round(at) : by > 0 ? Math.floor(at) : Math.ceil(at);
  const to = onStep((near + by) * s.step, s);
  // One typed past the scale's end goes no further out, nor back.
  return (to - value) * by > 0 ? to : value;
}

/** `value` with the decimals of the row's steps, or with its own where it has more. */
export function levelSays(value: number, s: LevelScale): string {
  const [n, d] = rational(value);
  const place = Math.min(s.place, 1 - String(d).length);
  return formatScaled(roundAt(n, d, place), place, s.units, s.unit);
}

/** `value` as a conversion takes it: a decimal written out, in its channel's own unit. */
export function levelGiven(value: number): string {
  const [n, d] = rational(value);
  const places = String(d).length - 1;
  const digits = String(n < 0n ? -n : n).padStart(places + 1, "0");
  const whole = digits.length - places;
  return `${n < 0n ? "-" : ""}${digits.slice(0, whole)}${places > 0 ? `.${digits.slice(whole)}` : ""}`;
}

/** `value` in `unit` by itself: in the unit it reads best in, with its own decimals. */
export function levelAlone(value: number, unit: string): string {
  const [n, d] = rational(value);
  const place = 1 - String(d).length;
  return formatScaled(roundAt(n, d, place), place, prefixedUnits(unit));
}

/** What a digital channel made from the one called `of` says of itself, its levels as they read. */
export const levelsAbout = (of: string, high: string, low: string): string =>
  low === high ? tr("from {channel}: high from {high}, low below it", { channel: of, high }) : tr("from {channel}: high from {high}, low from {low}", { channel: of, high, low });

/** `own`, or with a number after it where one of `taken` is that: what a channel made here is called while
 * nobody says. */
export function freeName(own: string, taken: readonly string[]): string {
  for (let [name, n] = [own, 2]; ; name = `${own} ${n++}`) if (!taken.includes(name)) return name;
}

/** That for a digital channel made from the one called `of`. */
export const digitalName = (of: string, taken: readonly string[]): string => freeName(`${of} digital`, taken);

/** The levels with the one at `end` at `to`, or no further than the other. */
export const levelTo = ({ low, high }: Thresholds, end: End, to: number): Thresholds => (end === "low" ? { low: Math.min(to, high), high } : { low, high: Math.max(to, low) });

/** The levels as the reader drags the one `held` to `to`. Where they are one, the way it goes says which
 * is held. */
export function dragged(at: Thresholds, held: End, to: number): { readonly held: End; readonly at: Thresholds } {
  const goes = at.low !== at.high || to === at.low ? held : to < at.low ? "low" : "high";
  return { held: goes, at: levelTo(at, goes, to) };
}

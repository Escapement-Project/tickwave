// How the times between pairs of edges spread: the scale they are drawn on, the bars that count
// them, the marks along it, and the round time a limit dragged along it takes. crates/present's
// spread.rs has the rule too, and testdata/view/spread.json what both keep to. And where a limit's
// field and what it parts stand beside its line.

import { formatInterval, ONE } from "./readouts.ts";

/** The room beside the shortest and the longest: this power of the ratio between them, and no less
 * than `ROOM`. */
const POWER = 0.15;
const ROOM = 1.02;
/** Where all are as long, a limit still wants somewhere to go. */
const ALONE = 1.5;
/** A dragged limit is as round as moves of this share of the scale allow. */
const STEPS = 60;
/** Below this ratio between its ends a scale is marked in even steps, above it by 1, 2 and 5. */
const EVEN = 4;

/** A round time along a scale, and where it lies on it, from 0 to 1. */
export interface Mark {
  readonly at: number;
  readonly says: string;
}

/** A scale of times in ticks, as long for each doubling. */
export class Spread {
  readonly from: number;
  readonly to: number;

  /** The scale for times from `shortest` to `longest`, and to `limit` where there is one. */
  constructor(shortest: number, longest: number, limit: number | null) {
    // Two edges at one tick have no place on it: they stand at its start.
    const [a, b] = [Math.max(1, shortest), Math.max(1, longest)];
    const room = a < b ? Math.max((b / a) ** POWER, ROOM) : ALONE;
    const l = limit === null ? null : Math.max(1, limit);
    this.from = Math.min(l ?? a, a) / room;
    this.to = Math.max(l ?? b, b) * room;
  }

  /** Where along it `ticks` lies, from 0 to 1. */
  at(ticks: number): number {
    return Math.max(0, Math.min(1, Math.log(ticks / this.from) / Math.log(this.to / this.from)));
  }

  /** The time at `at`, in ticks. */
  ticks(at: number): number {
    return this.from * (this.to / this.from) ** Math.max(0, Math.min(1, at));
  }

  /** The bounds of its bars, `most` bars at most, each the times from its own up to the next: none
   * is narrower than a tick, so that none stays empty only because no time can lie in it. */
  bars(most: number): number[] {
    const bounds = Array.from({ length: most + 1 }, (_, i) => Math.ceil(this.ticks(i / most)));
    const own = bounds.filter((b, i) => i === 0 || b !== bounds[i - 1]);
    if (own[0] <= 1) own[0] = 0;
    return own;
  }

  /** Round times along it, `most` at most; `rate` ticks are a second. */
  marks(rate: number, most: number): Mark[] {
    const [from, to] = [this.from / rate, this.to / rate];
    // None is finer than a tick, as no time lies between two; a tick may be a round time.
    const tick = (1 - 1e-9) / rate;
    const mark = (n: number, e: number): Mark => ({ at: this.at(n * 10 ** e * rate), says: round(n, e) });
    if (to / from < EVEN) {
      for (let e = -18; e < 18; e++) {
        for (const k of [1, 2, 5]) {
          const step = k * 10 ** e;
          const [a, b] = [Math.ceil(from / step), Math.floor(to / step)];
          if (b - a < most && step >= tick) return Array.from({ length: Math.max(0, b - a + 1) }, (_, i) => mark((a + i) * k, e));
        }
      }
      return [];
    }
    const [first, last] = [from, to].map((t) => Math.floor(Math.log10(t)));
    const each = (ks: readonly number[]) => {
      const all: [number, number][] = [];
      for (let e = first; e <= last; e++) {
        for (const k of ks) {
          const t = k * 10 ** e;
          if (t >= Math.max(from, tick) && t <= to) all.push([k, e]);
        }
      }
      return all;
    };
    const [fine, tens] = [each([1, 2, 5]), each([1])];
    const fits = fine.length <= most ? fine : tens;
    const every = Math.max(1, Math.ceil(fits.length / Math.max(1, most)));
    return fits.filter((_, i) => i % every === 0).map(([k, e]) => mark(k, e));
  }

  /** The limit that a pointer at `at` drags to, as a reader would type it; `by` steps on from it,
   * each the least that such a drag moves it by. */
  limit(at: number, rate: number, by = 0): string {
    const time = this.ticks(at) / rate;
    const e = Math.floor(Math.log10((time * Math.log(this.to / this.from)) / STEPS));
    return round(Math.max(1, Math.round(time / 10 ** e) + by), e);
  }
}

/** What parts the limit's field and the two counts beside it, and the least that does, CSS pixels. */
const GAP = 8;
const LEAST = 2;

/** How wide the drawing has to be for the field and both counts to stand by the line wherever that is. */
export function needs(field: number, [under, over]: readonly [number, number]): number {
  return field + under + over + Math.max(under, over) + 4 * LEAST;
}

/** Where the field and the two counts begin beside the line at `x` of `width`, each as wide as given: the
 * count under the limit left of the other, and each at its own side of the line where there is room for
 * that. */
export function places(width: number, x: number, field: number, [under, over]: readonly [number, number]): { readonly field: number; readonly past: readonly [under: number, over: number] } {
  const gap = (spare: number) => Math.max(LEAST, Math.min(GAP, spare));
  const around = (from: number) => ({ field: from, past: [from - gap(from - under) - under, from + field + gap(width - from - field - over)] as const });
  // As far left and as far right as the field goes with one of them at each side of it.
  const [first, last] = [under + LEAST, width - over - LEAST - field];
  const beside = [x, x - field].find((from) => from >= first && from <= last);
  if (beside !== undefined) return around(beside);
  const spare = (room: number) => (room - field - under - over) / 2;
  const [west, east] = [spare(x), spare(width - x)];
  if (east >= LEAST) {
    const from = x + field + gap(east);
    return { field: x, past: [from, from + under + gap(east)] };
  }
  if (west >= LEAST) {
    const from = x - field - gap(west) - over;
    return { field: x - field, past: [from - gap(west) - under, from] };
  }
  return around(Math.max(first, Math.min(last, x)));
}

/** `n` times ten to the power of `e` seconds, as readouts say it, without the zeros a round time
 * doesn't need. */
function round(n: number, e: number): string {
  while (n !== 0 && n % 10 === 0) [n, e] = [n / 10, e + 1];
  return e >= 0 ? formatInterval(n * 10 ** e, ONE) : formatInterval(n, { num: 10 ** -e, den: 1 });
}

// The time axis: labelled ticks at 1, 2 or 5 times a power of ten seconds, never closer than one
// tick of the recording, spaced so no two labels touch. Every label shares one unit.

import { rules } from "../rules.ts";
import type { Ratio } from "../source.ts";

export interface AxisTick {
  readonly tick: number;
  /** From the left of the plot, in CSS pixels. */
  readonly x: number;
  readonly label: string;
  readonly width: number;
}

/**
 * Ticks for the view [start, end) over `width` CSS pixels. A label is kept only where it fits
 * inside the plot whole.
 */
export function timeAxis(start: number, end: number, width: number, timebase: Ratio, measure: (label: string) => number, gap = 16): AxisTick[] {
  const flat = rules().timeAxis(start, end, width, timebase.num, timebase.den, measure, gap);
  return Array.from({ length: flat.length / 4 }, (_, k) => ({ tick: flat[4 * k], x: flat[4 * k + 1], label: flat[4 * k + 2], width: flat[4 * k + 3] }));
}

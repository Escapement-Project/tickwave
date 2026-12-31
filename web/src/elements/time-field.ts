// A time that a reader types over: the cursors' flags (flags.ts), and the ends of what is kept of a
// capture (trim-ends.ts).

import { formatInterval } from "../readouts.ts";
import type { Plot } from "../render/plot.ts";
import { readingStep, type RecordingInfo } from "../source.ts";
import { toTicks, typedTime } from "../time.ts";
import { trMark } from "../tr.ts";

/** What is said of one that can't be read. */
export const NO_TIME = trMark('Write a time as "12.4 ms"');

export const timeIn = (info: RecordingInfo, tick: number) => formatInterval(Math.round(tick), info.timebase, readingStep(info));

/** The tick typed in place of the time `shown`: a time, a number alone in the unit shown, or
 * "1234 ticks"; null where it is none. */
export function tickTyped(text: string, shown: string, info: RecordingInfo): number | null {
  const ticks = /^([-−]?)(\d+)\s*ticks?$/.exec(text.trim());
  if (ticks) return ticks[1] ? -Number(ticks[2]) : Number(ticks[2]);
  const time = typedTime(text, shown);
  return time && toTicks(time, info.timebase);
}

/** The width in CSS px that every time of `info` from `from` to `to` fits in, set `px` high: a field
 * stays as wide as its time changes. */
export function timeWidth(plot: Pick<Plot, "measure" | "palette">, info: RecordingInfo, px: number, [from, to]: readonly [number, number] = [0, info.length]): number {
  // The most digits before the point are just short of a second, a millisecond and so on.
  const second = info.timebase.num / info.timebase.den;
  const widest = (end: number) => [end, ...[1, 1e-3, 1e-6, 1e-9].map((s) => s * second * 0.999).filter((t) => t >= 1 && t < end)];
  const most = [...widest(to), ...(from < 0 ? widest(-from).map((t) => -t) : [])];
  return Math.ceil(Math.max(...most.map((t) => plot.measure(timeIn(info, t), `600 ${px}px ${plot.palette!.fontFigures}`))));
}

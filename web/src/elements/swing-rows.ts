// What the lines under an analog channel's row say of its rises and falls, and where on the plot
// each figure of them is, from what was timed of them (Source.swings).

import { formatCount, formatSourceInterval, formatValue } from "../readouts.ts";
import { channelM, mulDivFloor, type AnalogChannel, type Ratio, type Swings, type Way } from "../source.ts";
import { NONE, ownTicks, WAITS, widestTime, widestValue, type Cell } from "./measure-rows.ts";
import { SAMPLES_AT_MOST, type Span } from "./measured.ts";

const FIGURES = ["shortest", "median", "longest"] as const;
export type SwingGoes = `${"rise" | "fall"}-${(typeof FIGURES)[number] | "turned"}`;

/** The levels they are timed between until the reader sets others, as crates/present's `Levels`. */
export const LEVELS = ["10\u00a0%", "90\u00a0%"] as const;
/** What is said of a level that can't be read, as its `NO_LEVEL`. */
export const NO_LEVEL = "Not a level, such as 10\u00a0% or 0.8\u00a0V";

const wayOf = (falls: boolean) => (falls ? "fall" : "rise");

/** "1 rise", "42 falls". */
export const counted = (n: number, falls: boolean): string => `${formatCount(n)} ${wayOf(falls)}${n === 1 ? "" : "s"}`;

/** What a press on one goes to, in words. */
export function swingWords(goes: SwingGoes): string {
  const [way, which] = goes.split("-");
  return which === "turned" ? `${way} that turned back the farthest` : `${which} ${way}`;
}

/** How long the shortest, the median and the longest take; undefined while they are still to come. */
export function swingCells(way: Way | undefined, falls: boolean, c: AnalogChannel, timebase: Ratio): Cell[] {
  return FIGURES.map((which, k) => {
    if (!way?.figures) return way ? NONE : WAITS;
    const { lasts, at } = way.figures[k];
    const cell = { says: formatSourceInterval(lasts, timebase, channelM(c)) };
    return at === null ? cell : { ...cell, goes: `${wayOf(falls)}-${which}` as const };
  });
}

/** Those that turned back before the other level, each way there are some. */
export function turnedBack({ ways }: Swings, c: AnalogChannel): { readonly says: string; readonly title: string; readonly goes: SwingGoes }[] {
  return (ways ?? []).flatMap(({ back, farthest }, k) => {
    if (back === 0 || !farthest) return [];
    const says = counted(back, k === 1);
    return [{ says, title: `${says} turned back, at ${formatValue(farthest.value, c.resolution, c.unit, c.significant).trimEnd()} the farthest`, goes: `${wayOf(k === 1)}-turned` as const }];
  });
}

/** What else isn't timed, and why. */
export function untimed({ open, across }: Swings): string {
  const of = [[open, "under way at A or B"], [across, "with lost samples"]] as const;
  return of.filter(([n]) => n > 0).map(([n, why]) => `${formatCount(n)} ${why}`).join(", ");
}

/** Where the figure that `goes` names is. */
export function swingPlace(s: Swings, goes: SwingGoes, c: AnalogChannel): Span | null {
  const [name, which] = goes.split("-");
  const way = s.ways?.[name === "rise" ? 0 : 1];
  const figure = way?.figures?.[FIGURES.indexOf(which as (typeof FIGURES)[number])];
  const at = which === "turned" ? way?.farthest?.at : figure?.at;
  if (at === undefined || at === null) return null;
  const { num, den } = channelM(c);
  return { start: at, end: at + (figure ? mulDivFloor(figure.lasts, num, den) : 0) };
}

/** The widest a level's value, a count and a time get over at most `long` ticks: a rise and a fall
 * take two samples at the least, of as many as are read at most. */
export function widestSwing(c: AnalogChannel, range: { lo: number; hi: number } | null, long: number, timebase: Ratio): readonly [value: string, count: string, time: string] {
  const samples = Math.min(SAMPLES_AT_MOST, (ownTicks(c, long) * c.period.den) / c.period.num);
  const count = formatCount(Math.ceil(samples / 2)).replace(/\d/g, "8");
  return [widestValue(c, range, c.resolution, c.unit), `${count} rises`, widestTime(c, long, timebase)];
}

/** The rises and the falls as rows of a copy, as measure-rows' `SWING_HEADS` heads them. */
export function swingsCopied(s: Swings, c: AnalogChannel, timebase: Ratio): Cell[][] {
  const { levels, ways } = s;
  if (!levels || !ways) return [];
  return ways.map((way, k) => [
    { says: wayOf(k === 1) },
    ...levels.map(({ says }) => ({ says })),
    { says: formatCount(way.count) },
    ...swingCells(way, k === 1, c, timebase),
    { says: formatCount(way.back) },
  ]);
}

// A channel worked out from the capture's: a sensor's reading, power, or a difference
// (escapement-tickwave-import's `derive`, which says whether the figures make one).

import type { Derive } from "../web/src/convert/protocol.ts";
import type { Name } from "../web/src/render/names.ts";
import type { Channel } from "../web/src/source.ts";
import { levelsAbout } from "../web/src/two-levels.ts";
import { type Marked, tr, trMark } from "../web/src/tr.ts";

/** `d` with each channel it's worked out from by the name `of` gives it, and its own from `name`. */
export function renamed(d: Derive, name: string, of: (channel: string) => string): Derive {
  return d.rule === "sensor" || d.rule === "levels" ? { ...d, name, from: of(d.from) } : { ...d, name, from: [of(d.from[0]), of(d.from[1])] };
}

/** The channels `d` is worked out from. */
export const operands = (d: Derive): readonly string[] => (typeof d.from === "string" ? [d.from] : d.from);

/** Whether channel `c` of a recording is worked out from others of it. */
export const workedFrom = (c: Channel): boolean => (c.kind === "analog" && c.derived !== undefined) || (c.kind === "digital" && c.levels !== undefined);

/** `100mV` as `100 mV`. */
const spaced = (figure: string) => figure.trim().replace(/^([-+−]?[\d.]+)\s*/, "$1 ");

/** What `d` is worked out from, as its row says after its name. */
export function derivedAbout(d: Derive): string {
  switch (d.rule) {
    case "sensor": {
      const given = { name: d.from, output: spaced(d.output), reading: spaced(d.reading) };
      return d.zero ? tr("from {name}: {output} is {reading}, 0 at {zero}", { ...given, zero: spaced(d.zero) }) : tr("from {name}: {output} is {reading}", given);
    }
    case "power":
      return tr("from {name} × {other}", { name: d.from[0], other: d.from[1] });
    case "difference":
      return tr("from {name} − {other}", { name: d.from[0], other: d.from[1] });
    case "levels":
      return levelsAbout(d.from, spaced(d.high), spaced(d.low));
  }
}

/** What the sheet at `+ Row` draws a button for (worked-out.ts). */
export type Make = "current" | "power" | "difference" | "digital";

/** An analog channel to work from: its row's key, the name and the unit typed for it, and whether it
 * is worked out itself: only power takes a sensor's reading, and a digital one takes any. */
export interface Choice {
  readonly key: string;
  readonly name: Name;
  readonly unit: string;
  readonly added: boolean;
}

/** What `make` is worked out from: the word at each, in English for `of` to say, and the channels it can
 * be. One without a unit can be either factor of a power, for the reader to give it one. */
export function inputsOf(make: Make, all: readonly Choice[]): readonly { readonly word: Marked; readonly of: readonly Choice[] }[] {
  const stored = all.filter((c) => !c.added);
  const inUnit = (base: string) => all.filter((c) => c.unit === "" || c.unit.endsWith(base));
  switch (make) {
    case "current":
      return [{ word: trMark("Sensor"), of: stored.filter((c) => !c.unit.endsWith("A")) }];
    case "power":
      return [{ word: trMark("Voltage"), of: inUnit("V") }, { word: trMark("Current"), of: inUnit("A") }];
    case "difference":
      return [{ word: trMark("This"), of: stored }, { word: trMark("less"), of: stored }];
    case "digital":
      return [{ word: trMark("From"), of: all }];
  }
}

/** `text` as a decimal over 0, its digits and how many of them are decimals; null where it isn't one. */
function decimal(text: string): [bigint, number] | null {
  const m = /^(\d*)(?:[.,](\d*))?$/.exec(text.trim());
  const digits = m ? `${m[1]}${m[2] ?? ""}` : "";
  return /[1-9]/.test(digits) ? [BigInt(digits), m![2]?.length ?? 0] : null;
}

/** `a` times `b`, as exact as they are typed; null where one isn't a number over 0. */
export function product(a: string, b: string): string | null {
  const [x, y] = [decimal(a), decimal(b)];
  if (!x || !y) return null;
  const places = x[1] + y[1];
  const digits = String(x[0] * y[0]).padStart(places + 1, "0");
  const whole = digits.length - places;
  return `${digits.slice(0, whole)}.${digits.slice(whole)}`.replace(/\.?0*$/, "");
}

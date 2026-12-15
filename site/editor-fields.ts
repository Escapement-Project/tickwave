// What the annotation editor writes into a field of the hand-written file. Apart from the editor,
// so tests run it without the elements.

import { TIME_UNITS, formatInterval, formatScaled, roundAt, tickPlace, unitFor } from "../web/src/readouts.ts";
import { parseTime, toTicks } from "../web/src/time.ts";

/** A time for the file: as a decimal at the recording's resolution, which reads back as the same
 * tick, or as ticks where it would not. A plain space before the unit, for whoever edits the file
 * by hand next, where the readouts keep theirs from breaking. */
export function timeText(tick: number, timebase: { num: number; den: number }): string | number {
  const text = formatInterval(tick, timebase).replace(/\u00a0/g, " ");
  const back = parseTime(text);
  return back && toTicks(back, timebase) === tick ? text : tick;
}

/** A move, an alignment or a kept span's end as Save's settings write it for the converter or the
 * merge, which refuse a move or an alignment more than 0.01 of a tick off `tb`, its grid: as
 * `timeText` writes it where that reads back so close, else in the same unit with the fewest more
 * decimals that do. Two more always do, as `timeText`'s last digit is a tick's place. */
export function settingTime(ticks: number, tb: { num: number; den: number }): string {
  const field = `${ticks < 0 ? "-" : ""}${timeText(Math.abs(ticks), tb)}`;
  try {
    const whole = BigInt(Math.abs(ticks));
    const [n, d] = [whole * BigInt(tb.den), BigInt(tb.num)];
    const first = tickPlace(tb);
    const unit = unitFor(roundAt(n, d, first), first, TIME_UNITS);
    for (let p = first; p >= first - 2; p--) {
      const scaled = roundAt(n, d, p);
      if (within(scaled, p, whole, tb)) return `${ticks < 0 ? "-" : ""}${formatScaled(scaled, p, TIME_UNITS, unit).replace(/\u00a0/g, " ")}`;
    }
  } catch {
    // A step past an i128: the field's text.
  }
  return field;
}

const I128 = (1n << 127n) - 1n;

/** Whether `scaled` × 10^p seconds lies within 0.01 of tick `whole` at `tb`, as the converter and
 * the merge check it: 100 × |its ticks − whole| ≤ 1, in whole numbers, each held to an i128. */
function within(scaled: bigint, p: number, whole: bigint, tb: { num: number; den: number }): boolean {
  const held = (x: bigint) => {
    if (x > I128 || x < -I128 - 1n) throw new RangeError("past an i128");
    return x;
  };
  const ten = held(10n ** BigInt(Math.abs(p)));
  const [num, den] = [BigInt(tb.num), BigInt(tb.den)];
  // Its ticks are scaled × 10^p × num / den: both sides times den, and times 10^-p where p < 0.
  const [text, tick, bound] = p >= 0 ? [held(held(scaled * ten) * num), whole * den, den] : [held(scaled * num), held(whole * den * ten), held(den * ten)];
  const off = held(text - tick);
  return held((off < 0n ? -off : off) * 100n) <= bound;
}

/** An id made from a label, unlike every id in `taken`. */
export function idFrom(label: string, taken: ReadonlySet<string>): string {
  const base =
    label
      .toLowerCase()
      .normalize("NFKD")
      .replace(/[\u0300-\u036f]/g, "")
      .replace(/[^a-z0-9]+/g, "-")
      .replace(/^-+|-+$/g, "")
      .slice(0, 40)
      .replace(/-+$/, "") || "annotation";
  if (!taken.has(base)) return base;
  for (let n = 2; ; n++) if (!taken.has(`${base}-${n}`)) return `${base}-${n}`;
}

/** A time field's value `by` ticks later, written as `timeText` writes a time; as it is where `by`
 * is 0 or it reads as no time. */
export function shifted(value: string | number | undefined, by: number, timebase: { num: number; den: number }): string | number | undefined {
  if (by === 0 || value === undefined) return value;
  const spec = typeof value === "number" ? null : parseTime(value);
  const tick = typeof value === "number" ? value : spec ? toTicks(spec, timebase) : null;
  return tick === null || !Number.isFinite(tick) ? value : timeText(tick + by, timebase);
}

// Times as written in attributes and annotations: an integer tick count, or a decimal with a unit
// (s, ms, us, ns, ps; also µs). Converted to ticks exactly, rounding to the nearest tick.

import type { Ratio } from "./source.ts";

/** A Map, since a plain object also finds what every object has, such as `constructor`. */
const UNIT_EXP = new Map([["s", 0], ["ms", -3], ["us", -6], ["µs", -6], ["μs", -6], ["ns", -9], ["ps", -12]]);

/** A decimal number of seconds, mantissa × 10^exp. */
export interface Seconds {
  readonly mantissa: bigint;
  readonly exp: number;
}

export type TimeSpec = { readonly ticks: number } | { readonly seconds: Seconds };

/** Parses "1234" (ticks) or "317.85882 ms". Null when it is neither. */
export function parseTime(text: string): TimeSpec | null {
  const t = text.trim();
  if (/^\d+$/.test(t)) {
    const ticks = Number(t);
    return Number.isSafeInteger(ticks) ? { ticks } : null;
  }
  const m = /^(-?)(\d+)(?:\.(\d+))?\s*([a-zµμ]+)$/i.exec(t);
  if (!m) return null;
  const [, sign, int, frac = "", unit] = m;
  const e = UNIT_EXP.get(unit);
  if (e === undefined) return null;
  const mantissa = BigInt(int + frac);
  return { seconds: { mantissa: sign ? -mantissa : mantissa, exp: e - frac.length } };
}

/** A time typed in place of `shown`, a readout's: as `parseTime` reads it, but a number alone is in
 * the unit `shown` has, not in ticks. Null too for a number alone where `shown` has none. */
export function typedTime(text: string, shown: string): TimeSpec | null {
  const t = text.trim().replaceAll("−", "-");
  if (!/^-?\d+(\.\d+)?$/.test(t)) return parseTime(t);
  const unit = /[a-zµμ]+$/i.exec(shown)?.[0];
  return unit ? parseTime(`${t} ${unit}`) : null;
}

/** Seconds in ticks, `n / d` of them exactly, with `d` above 0. */
function fraction(s: Seconds, timebase: Ratio): [bigint, bigint] {
  // s.mantissa × 10^exp × num / den
  let n = s.mantissa * BigInt(timebase.num);
  let d = BigInt(timebase.den);
  if (s.exp >= 0) n *= 10n ** BigInt(s.exp);
  else d *= 10n ** BigInt(-s.exp);
  return [n, d];
}

/** Seconds to ticks, rounded to the nearest tick, halves away from zero. */
export function secondsToTicks(s: Seconds, timebase: Ratio): number {
  const [n, d] = fraction(s, timebase);
  const neg = n < 0n;
  const abs = neg ? -n : n;
  const q = (2n * abs + d) / (2n * d);
  return Number(neg ? -q : q);
}

export function toTicks(spec: TimeSpec, timebase: Ratio): number {
  return "ticks" in spec ? spec.ticks : secondsToTicks(spec.seconds, timebase);
}

/** The last whole tick at or before `spec` and the first at or after it, of a source whose ticks last
 * `m` of the recording's; the same tick twice where it falls on one. */
export function ticksAround(spec: TimeSpec, timebase: Ratio, m: Ratio): [number, number] {
  let [n, d] = "ticks" in spec ? [BigInt(spec.ticks), 1n] : fraction(spec.seconds, timebase);
  [n, d] = [n * BigInt(m.den), d * BigInt(m.num)];
  let floor = n / d;
  if (floor * d > n) floor -= 1n;
  return [Number(floor), Number(floor * d === n ? floor : floor + 1n)];
}

/** Seconds as a float, for scales and paddings where a tick's rounding does not matter. */
export function secondsValue(s: Seconds): number {
  return Number(s.mantissa) * 10 ** s.exp;
}

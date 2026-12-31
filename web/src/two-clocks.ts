// Two recordings of a merge whose clocks don't run alike: one is held at a place both have, and moved
// anywhere else it stretches about that place. The native viewer goes by the same rule
// (crates/egui/src/two_clocks.rs), both held to testdata/view/two-clocks.json.

import { mulDivFloor, type Ratio } from "./source.ts";
import { tr } from "./tr.ts";

/** Where a recording lies on the merge's axis: its tick `x` at `align + floor(x × stretch)`. Its ticks
 * are the merge's, as long as its clock says they are. */
export interface Lie {
  readonly align: number;
  readonly stretch: Ratio;
}

/** Of a clock that runs as the merge's axis does. */
export const ALIKE: Ratio = { num: 1, den: 1 };

/** A clock that is further off than one part in this many isn't lined up: the stretch stops there. */
const FURTHEST = 10n;

/** The most a stretch's denominator is, so that its product with a tick's own ratio stays exact. */
const FINEST = 2 ** 26;

/** Where tick `x` of the recording lies. */
export const placeOf = ({ align, stretch }: Lie, x: number) => align + mulDivFloor(x, stretch.num, stretch.den);

/** The recording's first tick that lies at merged tick `y` or later. */
export const tickAt = ({ align, stretch }: Lie, y: number) => 0 - mulDivFloor(align - y, stretch.den, stretch.num);

/** The recording held at its tick `pin`, once its tick `at` is moved to merged tick `to`. `term` is the
 * largest term of its sources' ticks as ratios of merged ones, which bounds the stretch's. */
export function stretched(lie: Lie, pin: number, at: number, to: number, term = 1): Lie {
  const held = placeOf(lie, pin);
  let [n, d] = [BigInt(to - held), BigInt(at - pin)];
  if (d === 0n) return lie;
  if (d < 0n) [n, d] = [-n, -d];
  const furthest = (n - d < 0n ? d - n : n - d) * FURTHEST > d;
  const stretch = furthest ? { num: Number(FURTHEST) + (n > d ? 1 : -1), den: Number(FURTHEST) } : nearest(n, d, Math.min(FINEST, Math.max(1, Math.floor(Number.MAX_SAFE_INTEGER / term / 2))));
  return about({ align: 0, stretch }, pin, held);
}

/** Let go: both clocks run alike again, and tick `pin` stays where it is. */
export const alike = (lie: Lie, pin: number): Lie => about({ align: 0, stretch: ALIKE }, pin, placeOf(lie, pin));

/** `lie` moved so that tick `pin` lies at merged tick `held`. */
const about = (lie: Lie, pin: number, held: number): Lie => ({ ...lie, align: held - placeOf({ ...lie, align: 0 }, pin) });

/** The ratio nearest `n / d` whose denominator is `most` at most, in lowest terms. */
function nearest(n: bigint, d: bigint, most: number): Ratio {
  const max = BigInt(most);
  // The convergents of its continued fraction, up to the last whose denominator fits.
  let [p0, q0, p1, q1] = [0n, 1n, 1n, 0n];
  let [a, b] = [n, d];
  while (b !== 0n) {
    const whole = a / b;
    if (q0 + whole * q1 > max) break;
    [p0, q0, p1, q1] = [p1, q1, p0 + whole * p1, q0 + whole * q1];
    [a, b] = [b, a - whole * b];
  }
  if (b !== 0n) {
    // Between the last two of them, the furthest that fits may be nearer still.
    const k = (max - q0) / q1;
    const [p, q] = [p0 + k * p1, q0 + k * q1];
    if (2n * b * q > d) [p1, q1] = [p, q];
  }
  return { num: Number(p1), den: Number(q1) };
}

/** How far its clock is off, and which way: `38.0 ppm slow` for one whose ticks are to be longer. */
export function driftText({ num, den }: Ratio): string {
  const [n, d] = [BigInt(num), BigInt(den)];
  const off = n > d ? n - d : d - n;
  if (off === 0n) return "";
  const of = (parts: bigint) => (2n * off * parts + d) / (2n * d);
  const decimals = (v: bigint, places: number) => `${v / 10n ** BigInt(places)}.${String(v % 10n ** BigInt(places)).padStart(places, "0")}`;
  const [tenths, whole] = [of(10_000_000n), of(1_000_000n)];
  const far = tenths === 0n ? tr("under 0.1 ppm") : tenths < 10_000n ? `${decimals(tenths, 1)} ppm` : whole < 10_000n ? `${whole.toLocaleString("en")} ppm` : `${decimals(of(10_000n), 2)} %`;
  return n > d ? tr("{amount} slow", { amount: far }) : tr("{amount} fast", { amount: far });
}

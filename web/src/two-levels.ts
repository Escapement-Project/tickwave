// The two levels that a digital channel is made at from an analog one, as the reader sets them.

import type { Thresholds } from "./source.ts";

export type End = keyof Thresholds;

/** What a digital channel made from the one called `of` is called while nobody says: with a number after
 * it where one of `taken` is that. */
export function digitalName(of: string, taken: readonly string[]): string {
  const own = `${of} digital`;
  for (let [name, n] = [own, 2]; ; name = `${own} ${n++}`) if (!taken.includes(name)) return name;
}

/** The levels as the reader takes the one `held` to `to`: neither goes past the other. Where they are
 * one, the way it goes says which is held. */
export function dragged({ low, high }: Thresholds, held: End, to: number): { readonly held: End; readonly at: Thresholds } {
  const goes = low !== high || to === low ? held : to < low ? "low" : "high";
  return { held: goes, at: goes === "low" ? { low: Math.min(to, high), high } : { low, high: Math.max(to, low) } };
}

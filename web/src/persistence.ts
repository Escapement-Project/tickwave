/**
 * Persistence views' words: the key's and the pointer readout's. A port of the Rust view core's
 * `persistence::key_words` and `reading_words`, held with it to testdata/view/persistence.json's
 * `words` rows.
 */

import { percent } from "./probe.ts";
import { formatCount, formatInterval } from "./readouts.ts";
import type { Ratio } from "./source.ts";

/** `n` occurrences, grouped in threes, one in the singular. */
const occurrences = (n: number) => (n === 1 ? "1 occurrence" : `${formatCount(n)} occurrences`);

/**
 * The key's words: `folded` occurrences folded of `total` where it is known, whether the fold is
 * `complete`, and whether the table gives a span, which the words for none name.
 */
export function keyWords(folded: number, total: number | null, complete: boolean, spanned: boolean): string {
  if (folded === 0 && (complete || total === 0)) return spanned ? "no occurrence in its span" : "no occurrence in the recording";
  if (complete) return `share of ${occurrences(folded)}`;
  if (total !== null) return `share of ${formatCount(folded)} so far, of ${formatCount(total)}`;
  return `share of ${formatCount(folded)} so far`;
}

/**
 * The pointer readout's words for one trace: `fromAnchor` ticks from the anchor at the source's
 * resolution, `step` the recording's ticks one of the source's spans (as `formatInterval` takes
 * it), and `count` of `folded` occurrences passing through the pixel.
 */
export function readingWords(fromAnchor: number, timebase: Ratio, step: Ratio, count: number, folded: number): string {
  // `formatInterval` gives a time before the anchor its minus sign.
  const at = `${fromAnchor > 0 ? "+" : ""}${formatInterval(fromAnchor, timebase, step)} from the anchor`;
  const of = `${formatCount(count)} of ${occurrences(folded)}`;
  return folded === 0 ? `${at} · ${of}` : `${at} · ${of}, ${percent(count / folded)}`;
}

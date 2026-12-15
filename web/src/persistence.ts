/**
 * Persistence views' rows, shade and words: the key's and the pointer readout's. A port of the Rust
 * view core's `persistence::rows`, `shade`, `key_words` and `reading_words`, held with it to
 * testdata/view/persistence.json's `rows`, `shade` and `words` rows.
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

/** A row a view lays a table out in: a digital trace's own, or the row every other trace shares,
 * each trace by its place in the table. */
export type PersistenceRow = { readonly digital: number } | { readonly analog: readonly number[] };

/** The rows a view lays out for a table whose traces are digital where `digital` says: each digital
 * trace a row of its own, in the table's order, and every other trace in one row at the place of
 * the first of them, as an overlay's row takes its place. */
export function rows(digital: readonly boolean[]): PersistenceRow[] {
  const out: PersistenceRow[] = [];
  let analog: number[] | null = null;
  digital.forEach((d, k) => {
    if (d) out.push({ digital: k });
    else if (analog) analog.push(k);
    else out.push({ analog: (analog = [k]) });
  });
  return out;
}

/** The share of the shade a pixel one occurrence passed through takes, of all of them's. */
const FLOOR = 0.2;

/** The opacity of a pixel that `count` of `folded` occurrences passed through, 0 to 255: none where
 * none did, and otherwise on the log of its share from 1/`folded` to all of them, `FLOOR` to 1. A
 * count past `folded` shades as all of them. */
export function shade(count: number, folded: number): number {
  if (count === 0 || folded === 0) return 0;
  const level = folded === 1 ? 1 : Math.log(count) / Math.log(folded);
  return Math.min(255, Math.max(0, Math.round((FLOOR + (1 - FLOOR) * level) * 255)));
}

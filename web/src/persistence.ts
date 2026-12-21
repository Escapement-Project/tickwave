/**
 * Persistence views' rows, shade and words: the key's, the pointer readout's and the readout's under
 * the plot. A port of the Rust view core's `persistence::rows`, `shade`, `key_words`,
 * `reading_words`, `readout_words`, `PIXELS_AT_MOST` and `fold_ratio`, held with it to
 * testdata/view/persistence.json's `rows`, `shade`, `words`, `readout` and `limits` rows.
 */

import type { DeclaredPersistence, PersistenceAnchor } from "./annotations.ts";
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

/** The key's words for an anchor on a channel this version can't read, `name` as the view shows
 * it: it can have no occurrence. */
export function unreadableWords(name: string): string {
  return `no occurrence: ${name} is unavailable to this version`;
}

/** The key's line for a trace on a channel this version can't read, `name` as the view shows it,
 * which draws nothing. */
export function unavailableWords(name: string): string {
  return `${name} unavailable to this version`;
}

/**
 * The pointer readout's words for one trace: `fromAnchor` ticks from the anchor at the source's
 * resolution, `step` the recording's ticks one of the source's spans (as `formatInterval` takes
 * it), and `count` of `folded` occurrences passing through the pixel.
 */
export function readingWords(fromAnchor: number, timebase: Ratio, step: Ratio, count: number, folded: number): string {
  const at = fromTheAnchor(fromAnchor, timebase, step);
  const of = `${formatCount(count)} of ${occurrences(folded)}`;
  return folded === 0 ? `${at} · ${of}` : `${at} · ${of}, ${percent(count / folded)}`;
}

/** `ticks` from the anchor at the source's resolution, as `readingWords` takes them: a plus sign
 * after the anchor, and the minus sign `formatInterval` gives a time before it. */
function fromTheAnchor(ticks: number, timebase: Ratio, step: Ratio): string {
  return `${ticks > 0 ? "+" : ""}${formatInterval(ticks, timebase, step)} from the anchor`;
}

/** A line of the readout under the plot: each figure's name and its words. */
export type ReadoutLine = readonly (readonly [string, string])[];

/**
 * The readout under a persistence view's plot, a line each: cursors `a` and `b` from the anchor,
 * and B − A where both are placed; and the selection's start and end from the anchor, either way
 * round, and its duration. Ticks, at the source's resolution as `readingWords` takes them.
 */
export function readoutWords(
  a: number | null,
  b: number | null,
  selection: readonly [number, number] | null,
  timebase: Ratio,
  step: Ratio,
): ReadoutLine[] {
  const out: ReadoutLine[] = [];
  if (a !== null) {
    const line: [string, string][] = [["A", fromTheAnchor(a, timebase, step)]];
    if (b !== null) line.push(["B", fromTheAnchor(b, timebase, step)], ["B − A", formatInterval(b - a, timebase, step)]);
    out.push(line);
  }
  if (selection) {
    const [start, end] = [Math.min(...selection), Math.max(...selection)];
    out.push([
      ["start", fromTheAnchor(start, timebase, step)],
      ["end", fromTheAnchor(end, timebase, step)],
      ["duration", formatInterval(end - start, timebase, step)],
    ]);
  }
  return out;
}

/** The most pixels a fold counts, over all its traces' rows: the view core's
 * `persistence::PIXELS_AT_MOST`. */
export const PIXELS_AT_MOST = 2 ** 24;

/** The pixel ratio a fold's grid takes: `dpr`, the page's, where the grid holds no more than `most`
 * pixels at it, `pixels` counting them at a ratio; else the largest ratio under that, down to 1.
 * At 1 a grid past it is the fold's to refuse. The view core's `persistence::fold_ratio`. */
export function foldRatio(dpr: number, pixels: (ratio: number) => number, most = PIXELS_AT_MOST): number {
  if (dpr <= 1 || pixels(dpr) <= most) return dpr;
  if (pixels(1) > most) return 1;
  let [under, over] = [1, dpr];
  for (let k = 0; k < 32; k++) {
    const mid = (under + over) / 2;
    if (pixels(mid) <= most) under = mid;
    else over = mid;
  }
  return under;
}

/** A row a view lays a table out in: a digital trace's own, or the row every other trace shares,
 * each trace by its place in the table. */
export type PersistenceRow = { readonly digital: number } | { readonly analog: readonly number[] };

/** The rows a view lays out for a table whose traces are digital where `digital` says, and on
 * channels this version can't read where `unavailable` says: each digital trace a row of its own,
 * in the table's order, and every other trace in one row at the place of the first of them, as an
 * overlay's row takes its place. A trace on a channel this version can't read draws nothing and
 * takes no row, nor a place in the analog row, which isn't laid out where it would hold none. */
export function rows(digital: readonly boolean[], unavailable: readonly boolean[] = []): PersistenceRow[] {
  const out: PersistenceRow[] = [];
  let analog: number[] | null = null;
  digital.forEach((d, k) => {
    if (unavailable[k]) return;
    if (d) out.push({ digital: k });
    else if (analog) analog.push(k);
    else out.push({ analog: (analog = [k]) });
  });
  return out;
}

/** Each trace's place among the looks of its row, by its place in the table, which its dash and
 * colour fall back on as an overlaid trace's do: 0 for a digital trace, alone in its row, and for
 * any other its place among the traces that aren't digital, those on channels this version can't
 * read included, so a trace keeps its look whether or not one before it can be read. */
export function places(digital: readonly boolean[]): number[] {
  let next = 0;
  return digital.map((d) => (d ? 0 : next++));
}

/** The share of the shade a pixel one occurrence passed through takes, of all of them's. */
const FLOOR = 0.2;

/** The window a table shows at a fixed scale, `span` ticks across the plot: centred on the anchor,
 * slid along to lie inside `around` where centring would cross it, so the scale holds; all of
 * `around` where it is shorter than `span`. */
export function windowAtScale(around: { start: number; end: number }, span: number): { start: number; end: number } {
  if (!(span < around.end - around.start)) return { start: around.start, end: around.end };
  const start = Math.min(Math.max(-span / 2, around.start), around.end - span);
  return { start, end: start + span };
}

/** Where a plot from `left` to `right`, CSS px, showing ticks `start` to `end` from the anchor,
 * draws the anchor's rule across its rows: the middle of the pixel tick 0 falls in, so a line one
 * pixel wide is crisp; null where that pixel is off the plot, or the window holds no time. The
 * view core's `persistence::anchor_rule`, which render draws by. */
export function anchorRule(start: number, end: number, left: number, right: number): number | null {
  if (!(end > start)) return null;
  const x = Math.round(left + ((0 - start) / (end - start)) * (right - left)) + 0.5;
  return x >= left && x <= right ? x : null;
}

/** The opacity of a pixel that `count` of `folded` occurrences passed through, 0 to 255: none where
 * none did, and otherwise on the log of its share from 1/`folded` to all of them, `FLOOR` to 1. A
 * count past `folded` shades as all of them. */
export function shade(count: number, folded: number): number {
  if (count === 0 || folded === 0) return 0;
  const level = folded === 1 ? 1 : Math.log(count) / Math.log(folded);
  return Math.min(255, Math.max(0, Math.round((FLOOR + (1 - FLOOR) * level) * 255)));
}

/** A table's anchors, as the Rust view core's `Persistence::anchors` orders them: the table's first,
 * then each trace's own that differs from it, each once; and each trace's anchor by its place
 * among them. A fold counts by these places. */
export function anchorsOf(table: DeclaredPersistence): { anchors: PersistenceAnchor[]; of: number[] } {
  const anchors = [table.anchor];
  const same = (a: PersistenceAnchor, b: PersistenceAnchor) => JSON.stringify(a) === JSON.stringify(b);
  const of = table.traces.map((t) => {
    if (t.anchor === null) return 0;
    const k = anchors.findIndex((a) => same(a, t.anchor!));
    return k >= 0 ? k : anchors.push(t.anchor) - 1;
  });
  return { anchors, of };
}

/** A table's label: its own, else its traces' channel names joined by " / ", as an overlay's, each
 * as `name` shows it. */
export function tableLabel(table: DeclaredPersistence, name: (channel: string) => string = (c) => c): string {
  return table.label ?? table.traces.map((t) => name(t.channel)).join(" / ");
}

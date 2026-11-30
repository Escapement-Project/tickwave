// The annotation lane: spans as brackets, points as ticks, each with its label where it fits.
// Brackets take lanes first, in order of start, so a long label never pushes a later bracket out.
// Then each label goes in the room its lane leaves around its bracket: whole if it fits, cut with
// an ellipsis if not, from its `cut` form where it has one, and left off when fewer than six
// characters would show. A bracket with no free lane is not drawn.

import { elide } from "./fit.ts";

export interface NoteIn {
  readonly id: string;
  readonly start: number;
  readonly end: number | null;
  readonly label: string | null;
  /** Where the note takes its lane and its label, as a point there, whatever its span: an alias of
   * a decoded item, at its anchor in every state. Its bracket is still drawn over its span. */
  readonly at?: number;
  /** The label in the order it is cut from, where the whole doesn't fit: an alias's with its
   * item's figures first. */
  readonly cut?: string | null;
}

export interface NoteOut {
  readonly id: string;
  readonly lane: number;
  /** The bracket, clipped to the plot; x0 === x1 for a point. */
  readonly x0: number;
  readonly x1: number;
  readonly point: boolean;
  /** The label as drawn, or null. */
  readonly label: string | null;
  /** The label's left edge. */
  readonly labelX: number;
  /** The extent the note takes in its lane: bracket and label. */
  readonly left: number;
  readonly right: number;
}

/** An alias's label, which joins its own words and its item's (ANNOTATIONS.md, "Decoded items":
 * "30 MHz asked: 17,201 transfers, …"), in the order a lane cuts it from: the item's figures first,
 * its own words after them. Null where it joins none. */
export function figuresFirst(label: string | null, own: string | null | undefined): string | null {
  return label && own && label.startsWith(`${own}: `) ? `${label.slice(own.length + 2)} (${own})` : null;
}

export function layoutNotes(
  notes: readonly NoteIn[],
  toX: (tick: number) => number,
  left: number,
  right: number,
  lanes: number,
  measure: (s: string) => number,
  gap = 8,
): NoteOut[] {
  // Pass 1: brackets into lanes.
  const lastRight = new Array<number>(lanes).fill(-Infinity);
  const placed: { n: NoteIn; lane: number; x0: number; x1: number; point: boolean; ax: number | null }[] = [];
  for (const n of notes) {
    const a = toX(n.start);
    const b = n.end === null ? a : toX(n.end);
    const ax = n.at === undefined ? null : toX(n.at);
    if ((ax ?? b) < left || (ax ?? a) > right) continue;
    const point = n.end === null;
    const x0 = Math.max(a, left);
    const x1 = Math.min(b, right);
    const lo = ax !== null ? ax - 2 : point ? x0 - 2 : x0;
    // Brackets may touch: one span often ends at the tick the next starts. Of the free lanes,
    // take the one free longest, so the labels to come get the most room.
    let best = -1;
    for (let lane = 0; lane < lanes; lane++) {
      if (lastRight[lane] <= lo + 0.5 && (best < 0 || lastRight[lane] < lastRight[best])) best = lane;
    }
    if (best >= 0) {
      lastRight[best] = ax !== null ? ax + 2 : point ? x0 + 2 : x1;
      placed.push({ n, lane: best, x0, x1, point, ax });
    }
  }
  // Pass 2: labels into the room between neighbours in the same lane.
  const out: NoteOut[] = [];
  for (let lane = 0; lane < lanes; lane++) {
    const row = placed.filter((p) => p.lane === lane);
    let used = left - gap;
    // A note at an anchor takes its room there, as a point.
    const startOf = (q: (typeof row)[number]) => (q.ax !== null ? q.ax - 2 : q.point ? q.x0 - 2 : q.x0);
    row.forEach((p, i) => {
      const nextLeft = i + 1 < row.length ? startOf(row[i + 1]) : right + gap;
      const lo = used + gap;
      const hi = nextLeft - gap;
      const anchored = p.ax !== null;
      const px = p.ax ?? p.x0;
      const bracketLeft = anchored ? px - 2 : p.point ? p.x0 - 2 : p.x0;
      const bracketRight = anchored ? px + 2 : p.point ? p.x0 + 2 : p.x1;
      let label: string | null = null;
      let labelX = px;
      if (p.n.label) {
        if (p.point || anchored) {
          // A point's label sits to its right, or to its left where there is no room.
          const w = measure(p.n.label);
          if (px + 4 + w <= Math.min(hi, right)) [label, labelX] = [p.n.label, px + 4];
          else if (px - 4 - w >= Math.max(lo, left)) [label, labelX] = [p.n.label, px - 4 - w];
          else {
            const cut = elide(p.n.cut ?? p.n.label, Math.min(hi, right) - px - 4, measure);
            if (cut) [label, labelX] = [cut, px + 4];
          }
        } else {
          const room = Math.min(hi, right) - Math.max(lo, left);
          const whole = measure(p.n.label) <= room;
          const cut = whole ? p.n.label : elide(p.n.cut ?? p.n.label, room, measure);
          if (cut) {
            const w = measure(cut);
            const centre = (p.x0 + p.x1) / 2;
            labelX = Math.min(Math.max(centre - w / 2, Math.max(lo, left)), Math.min(hi, right) - w);
            label = cut;
          }
        }
      }
      const w = label ? measure(label) : 0;
      const l = label ? Math.min(bracketLeft, labelX) : bracketLeft;
      const r = label ? Math.max(bracketRight, labelX + w) : bracketRight;
      used = r;
      out.push({ id: p.n.id, lane, x0: p.x0, x1: p.x1, point: p.point, label, labelX, left: l, right: r });
    });
  }
  return out;
}

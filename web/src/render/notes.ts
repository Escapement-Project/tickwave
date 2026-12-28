// The annotation lane: spans as brackets, points as ticks, each with its label where it fits.
// Brackets take lanes first, in order of start, so a long label never pushes a later bracket out.
// Then each label goes in the room its lane leaves around its bracket: whole if it fits, cut with
// an ellipsis if not, and left off when fewer than six characters would show. A bracket with no
// free lane is not drawn.

import { elide } from "./fit.ts";

export interface NoteIn {
  readonly id: string;
  readonly start: number;
  readonly end: number | null;
  readonly label: string | null;
  /** Where the note takes its lane and its label, as a point there, whatever its span: an alias of
   * a decoded item, at its anchor in every state. Its bracket is still drawn over its span. */
  readonly at?: number;
  /** It has the first lane to itself where it lies, before any other note. */
  readonly first?: boolean;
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

interface Placed {
  readonly n: NoteIn;
  readonly lane: number;
  readonly x0: number;
  readonly x1: number;
  readonly point: boolean;
  readonly ax: number | null;
}

/** The brackets that meet the plot, each in one of `lanes`, and whether every one found room. */
function bracketsIn(notes: readonly NoteIn[], toX: (tick: number) => number, left: number, right: number, lanes: number): { placed: Placed[]; all: boolean } {
  const first = notes.find((n) => n.first);
  const beside = (a: number, b: number) => !first || b < toX(first.start) - 2 || a > toX(first.end ?? first.start) + 2;
  const lastRight = new Array<number>(lanes).fill(-Infinity);
  const placed: Placed[] = [];
  let all = true;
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
    for (let lane = n === first || beside(lo, b) ? 0 : 1; lane < (n === first ? 1 : lanes); lane++) {
      if (lastRight[lane] <= lo + 0.5 && (best < 0 || lastRight[lane] < lastRight[best])) best = lane;
    }
    if (best >= 0) {
      // A sub-lane's right edge never moves back: a note tucked into the leeway ends before it.
      lastRight[best] = Math.max(lastRight[best], ax !== null ? ax + 2 : point ? x0 + 2 : x1);
      placed.push({ n, lane: best, x0, x1, point, ax });
    } else all = false;
  }
  return { placed, all };
}

/** Whether every one of `notes` has a bracket in one lane. */
export const inOneLane = (notes: readonly NoteIn[], toX: (tick: number) => number, left: number, right: number): boolean =>
  bracketsIn(notes, toX, left, right, 1).all;

export function layoutNotes(
  notes: readonly NoteIn[],
  toX: (tick: number) => number,
  left: number,
  right: number,
  lanes: number,
  measure: (s: string) => number,
  gap = 8,
): NoteOut[] {
  const { placed } = bracketsIn(notes, toX, left, right, lanes);
  // Labels into the room between neighbours in the same lane.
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
          // A point's label sits to its right, or to its left where there is no room. Where no
          // width fits either side, and no cut fits the right, nothing is measured.
          const room = Math.min(hi, right) - px - 4;
          if (room >= 0 || px + 4 <= Math.min(hi, right) || px - 4 >= Math.max(lo, left)) {
            const w = measure(p.n.label);
            if (px + 4 + w <= Math.min(hi, right)) [label, labelX] = [p.n.label, px + 4];
            else if (px - 4 - w >= Math.max(lo, left)) [label, labelX] = [p.n.label, px - 4 - w];
            else {
              const cut = elide(p.n.label, room, measure);
              if (cut) [label, labelX] = [cut, px + 4];
            }
          }
        } else {
          const room = Math.min(hi, right) - Math.max(lo, left);
          // No cut fits a room under nothing: `elide` would measure it only to say so.
          const cut = room >= 0 ? elide(p.n.label, room, measure) : null;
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

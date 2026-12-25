// Where the reading at the pointer goes, as crates/egui/src/probe.rs's `place` puts it: beside the row
// it reads, on the side toward the middle of the rows, never over that row; inside a row at least
// three readings tall, beside the pointer at its height, clear of what the row draws there. Where a
// tall row has no clear place on either side of the pointer, and in every other row, beside the
// row; where neither side of the row has room, on one line over the time axis, so it covers no row
// it could be compared with, or beside the row where the axis is off screen.
// Across, a marked pulse's reading is centred under the pulse; any other sits beside the pointer's
// x, to its left, the right where the left has no room on screen. Always inside the part of the
// view on screen. In the plot's CSS pixels.

/** Room between the reading and what it sits beside. */
export const GAP = 6;
/** Half the plot's crosshair, which a reading beside the pointer keeps clear of. */
export const CURSOR = 10;

export interface Rect {
  readonly left: number;
  readonly top: number;
  readonly right: number;
  readonly bottom: number;
}

export interface Size {
  readonly w: number;
  readonly h: number;
}

export interface Placement {
  readonly x: number;
  readonly y: number;
  /** On one line, its lines joined. */
  readonly one: boolean;
}

/** Whether a row takes its readings inside it: at least three times as tall as the tallest reading
 * its kind gives, whatever reading it shows. A tall row isn't washed while it is read. */
export function tall(rowHeight: number, tallestHeight: number): boolean {
  return rowHeight >= 3 * tallestHeight;
}

export interface Where {
  /** The reading's size on its lines, and on one, asked for only where its lines don't fit: the
   * caller measures it on the page. */
  readonly size: Size;
  readonly one: () => Size;
  readonly pointer: { readonly x: number; readonly y: number };
  /** The row read, and whether it is tall. */
  readonly row: { readonly top: number; readonly height: number };
  readonly tall: boolean;
  /** From the first channel row's top to the last's bottom. */
  readonly rows: { readonly top: number; readonly bottom: number; readonly count: number };
  /** The plot's left and right, the plot's whole height, and the time axis's band, if it has one. */
  readonly plot: { readonly left: number; readonly right: number; readonly height: number };
  readonly axis: { readonly top: number; readonly bottom: number } | null;
  /** The part of the plot on screen. */
  readonly visible: Rect;
  /** The middle of the marked pulse it measures, which it goes under; null for a reading beside
   * the pointer. */
  readonly under: number | null;
  /** What a tall row draws over x0..x1, as y spans: what a reading inside it keeps clear of. */
  readonly trace: (x0: number, x1: number) => readonly (readonly [number, number])[];
}

export function place(w: Where): Placement {
  const { size, pointer: p, row, plot, visible } = w;
  const keep = (x: number, y: number, s: Size, isOne: boolean): Placement => ({
    x: Math.max(visible.left, Math.min(visible.right - s.w, x)),
    y: Math.max(visible.top, Math.min(visible.bottom - s.h, y)),
    one: isOne,
  });
  const bottom = row.top + row.height;
  if (w.tall) {
    // Beside the pointer, at its height where the row leaves room, else moved up or down to the
    // nearest place clear of what it draws: to its left, or to its right where that is nearer its
    // height or the left has no room on screen.
    const [lo, hi] = [Math.max(row.top, visible.top) + GAP, Math.min(bottom, visible.bottom) - GAP - size.h];
    const at = Math.max(lo, Math.min(Math.max(hi, lo), p.y - size.h / 2));
    const clear = (x: number): number | null => {
      const free = clearOf(w.trace(x, x + size.w), size.h);
      for (let d = 0; at - d >= lo || at + d <= hi; d += 2) {
        if (at - d >= lo && at - d <= hi && free(at - d)) return at - d;
        if (at + d >= lo && at + d <= hi && free(at + d)) return at + d;
      }
      return null;
    };
    const room = (x: number) => x >= Math.max(plot.left, visible.left) && x + size.w <= Math.min(plot.right, visible.right);
    const [left, right] = [p.x - CURSOR - GAP - size.w, p.x + CURSOR + GAP];
    let best: { x: number; y: number } | null = null;
    for (const x of [left, right]) {
      // Clear at the pointer's height on the left: nothing on the right is nearer it.
      if (!room(x) || best?.y === at) continue;
      const y = clear(x);
      if (y === null) continue;
      if (!best || Math.abs(y + size.h / 2 - p.y) < Math.abs(best.y + size.h / 2 - p.y)) best = { x, y };
    }
    if (best) return keep(best.x, best.y, size, false);
  }
  // Across, `width` wide.
  const across = (width: number): number => {
    if (w.under !== null) return Math.max(plot.left, Math.min(Math.max(plot.left, plot.right - width), w.under - width / 2));
    const [lo, hi] = [Math.max(plot.left, visible.left), Math.min(plot.right, visible.right)];
    const [left, right] = [p.x - CURSOR - GAP - width, p.x + CURSOR + GAP];
    if (left >= lo) return left;
    if (right + width <= hi) return right;
    return Math.max(lo, Math.min(hi - width, left));
  };
  // Beside the row on the side toward the middle, or the other where only it is on screen.
  const below = row.top + row.height / 2 <= (w.rows.top + w.rows.bottom) / 2;
  const beside = (s: Size): { x: number; y: number } | null => {
    const x = across(s.w);
    const [b, a] = [bottom + GAP, row.top - GAP - s.h];
    const fits = (y: number) => y >= visible.top && y + s.h <= visible.bottom;
    if ((below && fits(b)) || (!below && fits(b) && !fits(a))) return { x, y: b };
    if ((!below && fits(a)) || (below && !fits(b) && fits(a))) return { x, y: a };
    return null;
  };
  if (w.rows.count > 1 || Math.max(row.top, plot.height - bottom) >= size.h + GAP) {
    const r = beside(size);
    if (r) return keep(r.x, r.y, size, false);
    const onScreen = w.axis !== null && w.axis.top >= visible.top && w.axis.bottom <= visible.bottom;
    const o = onScreen ? null : beside(w.one());
    if (o) return keep(o.x, o.y, w.one(), true);
  }
  const one = w.one();
  const x = across(one.w);
  const axis = w.axis ?? { top: bottom, bottom: bottom + one.h };
  return keep(x, (axis.top + axis.bottom) / 2 - one.h / 2, one, true);
}

/** For a reading `h` tall, whether a place `y` keeps GAP clear of every span of `spans`, each
 * `[a, b]` with a <= b: the spans merged where they meet, then the first not wholly above `y`
 * found by halving. Where a span isn't in order, as one with a NaN end, each span is tried. */
export function clearOf(spans: readonly (readonly [number, number])[], h: number): (y: number) => boolean {
  if (!spans.every(([a, b]) => a <= b)) return (y) => spans.every(([a, b]) => y > b + GAP || y + h < a - GAP);
  const merged: [number, number][] = [];
  for (const [a, b] of [...spans].sort((p, q) => p[0] - q[0])) {
    const last = merged.at(-1);
    if (last && a <= last[1]) last[1] = Math.max(last[1], b);
    else merged.push([a, b]);
  }
  return (y) => {
    let [i, j] = [0, merged.length];
    while (i < j) {
      const m = (i + j) >> 1;
      if (y > merged[m][1] + GAP) i = m + 1;
      else j = m;
    }
    return i === merged.length || y + h < merged[i][0] - GAP;
  };
}

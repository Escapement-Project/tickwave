// Text fitted to the room it is drawn in: a note's label cut with an ellipsis, and a name squeezed
// by fillText's maxWidth, no further than SQUEEZE of its width, then cut as a label is.

const ELLIPSIS = "…";

/** The least share of its width a name is squeezed to; a name that needs more is cut. */
export const SQUEEZE = 0.6;

/** The longest prefix of `text` that, with an ellipsis, fits `room`; null below `least` characters. */
export function elide(text: string, room: number, measure: (s: string) => number, least = 6): string | null {
  if (measure(text) <= room) return text;
  let lo = 0;
  let hi = text.length;
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1;
    if (measure(text.slice(0, mid).trimEnd() + ELLIPSIS) <= room) lo = mid;
    else hi = mid - 1;
  }
  return lo >= least ? text.slice(0, lo).trimEnd() + ELLIPSIS : null;
}

/** `name` as it is drawn with `room` as fillText's maxWidth: whole where that squeezes it to no less
 * than SQUEEZE of its width, else cut with an ellipsis to fit at that squeeze; null where fewer than
 * six characters would show. */
export function fitName(name: string, room: number, measure: (s: string) => number): string | null {
  return room > 0 ? elide(name, room / SQUEEZE, measure) : null;
}

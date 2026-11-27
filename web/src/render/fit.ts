// Text fitted to the room it is drawn in: a note's label cut with an ellipsis, a name squeezed by
// fillText's maxWidth, no further than SQUEEZE of its width, then cut as a label is, and a line of
// parts shown as far as it holds them whole.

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

/** Shows as many of `parts`, from the first, as `line` holds whole, and hides the rest. The first
 * `keep` are shown even where they don't fit. `line` clips what overflows it, on one line. */
export function fitParts(line: HTMLElement, parts: ArrayLike<HTMLElement>, keep = 0): void {
  for (let i = 0; i < parts.length; i++) parts[i].hidden = false;
  for (let n = parts.length; n > keep && line.scrollWidth > line.clientWidth; n--) parts[n - 1].hidden = true;
}

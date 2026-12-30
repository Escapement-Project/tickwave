// Text fitted to the room it is drawn in: a note's label cut with an ellipsis, a name squeezed by
// fillText's maxWidth, no further than SQUEEZE of its width, then cut as a label is, and a line of
// parts shown as far as it holds them whole.

const ELLIPSIS = "…";

/** The fewest characters a cut keeps. */
const LEAST = 6;

/** The least share of its width a name is squeezed to; a name that needs more is cut. */
export const SQUEEZE = 0.55;

/** The least share of its width a name of `LEAST` characters or fewer is squeezed to. No cut can
 * shorten it, so past this it is not drawn at all. */
export const SQUEEZE_SHORT = 0.45;

/** The share of its width `name` may be squeezed to before it is cut or left off. */
export function squeezeFor(name: string): number {
  return name.length <= LEAST ? SQUEEZE_SHORT : SQUEEZE;
}

/** Whether `name` is a wire's path through a simulator's scopes, as `top.i2c.scl`: many of a recording
 * then begin alike, and its end says which it is. */
export const isPath = (name: string): boolean => /^[\p{Alphabetic}_\\$]\S*[./][^\s./]+$/u.test(name);

/** `names` as a list to choose from has them: without the scopes that all of them share, where they are
 * paths. */
export function unscoped(names: readonly string[]): string[] {
  if (names.length === 0 || !names.every(isPath)) return [...names];
  // As far as, and with, the last separator before `end`.
  const scopes = (end: number) => names[0].slice(0, Math.max(names[0].lastIndexOf(".", end), names[0].lastIndexOf("/", end)) + 1);
  let shared = scopes(names[0].length);
  while (shared !== "" && !names.every((n) => n.startsWith(shared))) shared = shared.length > 1 ? scopes(shared.length - 2) : "";
  return names.map((n) => n.slice(shared.length));
}

/** `n` characters of `text` and an ellipsis for the rest: its first, or its last where it's to keep its
 * `end`. */
const cutTo = (text: string, n: number, end: boolean): string => (end ? ELLIPSIS + text.slice(text.length - n) : text.slice(0, n).trimEnd() + ELLIPSIS);

/** The most of `text` that, with an ellipsis, fits `room`; null below `least` characters. */
export function elide(text: string, room: number, measure: (s: string) => number, least = LEAST, end = false): string | null {
  if (measure(text) <= room) return text;
  let lo = 0;
  let hi = text.length;
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1;
    if (measure(cutTo(text, mid, end)) <= room) lo = mid;
    else hi = mid - 1;
  }
  return lo >= least ? cutTo(text, lo, end) : null;
}

/** `elide` for a name: a path keeps its end. */
export const elideName = (name: string, room: number, measure: (s: string) => number, least = LEAST): string | null => elide(name, room, measure, least, isPath(name));

/** The least room in which `fitName` shows `name`: six characters and the ellipsis, or the whole of
 * a shorter name, at its squeeze. */
export function leastRoom(name: string, measure: (s: string) => number): number {
  const least = name.length <= LEAST ? name : cutTo(name, LEAST, isPath(name));
  return measure(least) * squeezeFor(name);
}

/** `name` as it is drawn with `room` as fillText's maxWidth: whole where that squeezes it to no less
 * than its share (`squeezeFor`), else cut with an ellipsis to fit at that squeeze; null where fewer
 * than six characters would show. */
export function fitName(name: string, room: number, measure: (s: string) => number): string | null {
  return room > 0 ? elideName(name, room / squeezeFor(name), measure) : null;
}

/** Shows as many of `parts`, from the first, as `line` holds whole, and hides the rest. The first
 * `keep` are shown even where they don't fit. `line` clips what overflows it, on one line. */
export function fitParts(line: HTMLElement, parts: ArrayLike<HTMLElement>, keep = 0): void {
  for (let i = 0; i < parts.length; i++) parts[i].hidden = false;
  for (let n = parts.length; n > keep && line.scrollWidth > line.clientWidth; n--) parts[n - 1].hidden = true;
}

// A window's answer on its way from the decode worker to the page. Most of a panned window's items
// were in the answer before it, and the page would spend longer copying them again than drawing
// them: the worker posts such an item as its place there. Its paint goes as one array of numbers.

import { byKey, type ItemAnswer, type LaneAnswer, type PostedLane, type SessionLane } from "./protocol.ts";

/** Each decode's items as last posted, by its key and the analysis's place. The worker and the page
 * each keep one, and they agree while the page unpacks every answer, in the order it was packed. */
export class Posted {
  readonly #decodes = new Map<string, Map<number, readonly ItemAnswer[]>>();

  /** `lanes` as the worker posts them, at once. */
  pack(key: string, lanes: readonly SessionLane[]): PostedLane[] {
    return lanes.map(({ paint, ...rest }) => {
      const lane: LaneAnswer = paint ? { ...rest, paint: Float64Array.from(paint.flat()) } : rest;
      if (!lane.items) return lane;
      const before = this.#swap(key, lane.analysis, lane.items);
      let at = 0;
      const items = lane.items.map((item) => {
        while (at < before.length && byKey(before[at].key, item.key) < 0) at++;
        return at < before.length && same(before[at], item) ? at : item;
      });
      return { ...lane, items };
    });
  }

  /** What the worker packed: an item the page held is the same object again. */
  unpack(key: string, lanes: readonly PostedLane[]): LaneAnswer[] {
    return lanes.map((lane) => {
      if (!lane.items) return lane as LaneAnswer;
      const items: ItemAnswer[] = [];
      const before = this.#swap(key, lane.analysis, items);
      for (const item of lane.items) items.push(typeof item === "number" ? before[item] : item);
      return { ...lane, items };
    });
  }

  forget(key: string): void {
    this.#decodes.delete(key);
  }

  /** Keeps `items` as analysis `analysis`'s; those kept before. */
  #swap(key: string, analysis: number, items: readonly ItemAnswer[]): readonly ItemAnswer[] {
    let kept = this.#decodes.get(key);
    if (!kept) this.#decodes.set(key, (kept = new Map()));
    const before = kept.get(analysis) ?? [];
    kept.set(analysis, items);
    return before;
  }
}

/** Whether two values the session wrote as JSON are the same: it writes an item's fields in one
 * order. */
function same(a: unknown, b: unknown): boolean {
  if (a === b) return true;
  if (typeof a !== "object" || typeof b !== "object" || a === null || b === null) return false;
  const [was, is] = [Object.values(a), Object.values(b)];
  return was.length === is.length && was.every((v, i) => same(v, is[i]));
}

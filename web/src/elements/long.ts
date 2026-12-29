// What a decoder's list says of its rows where they are too many to have them all: how many come
// before and after the part it has, about when one not decoded yet is, where the recording has
// some, and all of them, read through for a file.

import type { Listed } from "../decode/protocol.ts";
import type { ViewDecode } from "../decode/tracks.ts";
import type { Part } from "./reel.ts";

/** In how many columns of the recording the counts say how many rows there are. */
export const COLUMNS = 2048;

export class Long {
  readonly part: Part;
  /** What is counted: its rows, or its text's bytes; null where other kinds are counted with it. */
  readonly counts: "rows" | "bytes" | null;
  readonly #at: Listed;
  /** How many come before each edge of the columns, and the last all of them. */
  readonly #before: Float64Array;
  readonly #column: number;
  readonly #decode: ViewDecode;
  /** The line naming each column, where a file of its rows has one. */
  readonly #header: string | null;

  constructor(at: Listed, before: Float64Array, length: number, there: { readonly rows: number; readonly header: string | null; readonly text: boolean }, decode: ViewDecode) {
    this.part = { length: there.rows, before: at.first, counted: at.end - at.first, after: at.total - at.end, exact: at.exact };
    this.counts = there.text ? "bytes" : at.apart ? "rows" : null;
    [this.#at, this.#before, this.#column, this.#decode, this.#header] = [at, before, length / COLUMNS, decode, there.header];
  }

  /** Whether a row that starts at `tick` is there. */
  has(tick: number): boolean {
    const [start, end] = this.#at.at;
    return (tick >= start || this.part.before <= 0) && (tick < end || this.part.after <= 0);
  }

  /** Asked for again it has more rows: those in sight came first. */
  get more(): boolean {
    return this.#at.more;
  }

  /** The start of the stretch it has the rows of. */
  get from(): number {
    return this.#at.at[0];
  }

  /** Where the recording has rows, in order: once for each column. */
  get marks(): Float64Array {
    const c = this.#before;
    const some = Array.from({ length: c.length - 1 }, (_, k) => k).filter((k) => c[k + 1] > c[k]);
    return Float64Array.from(some, (k) => (k + 0.5) * this.#column);
  }

  /** About when the row with `n` before it starts, and within how many ticks. */
  when(n: number): readonly [tick: number, within: number] {
    const c = this.#before;
    let [lo, hi] = [0, c.length - 1];
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      if (c[mid] > n) hi = mid;
      else lo = mid + 1;
    }
    // The first edge with more before it ends the column the row starts in.
    const k = Math.max(0, lo - 1);
    const share = c[k + 1] > c[k] ? Math.max(0, Math.min(1, (n - c[k]) / (c[k + 1] - c[k]))) : 0;
    return [(k + share) * this.#column, this.#column];
  }

  /** All its rows as a file has them, some at a time, with the share of them read. Leaves off where
   * `stop` is aborted; fails where a change of the decode let them go. */
  async *all(stop: AbortSignal): AsyncGenerator<{ readonly text: string; readonly rows: number; readonly share: number }> {
    const d = this.#decode;
    let over = false;
    try {
      if (this.#header !== null) yield { text: `${this.#header}\n`, rows: 0, share: 0 };
      for (let got = await d.listAll("begin"); !stop.aborted; got = await d.listAll("on")) {
        over = got === null || got.share === 1;
        if (!got) throw new Error("The decode changed while its rows were read.");
        yield got;
        if (over) return;
      }
    } finally {
      if (!over) await d.listAll("stop");
    }
  }
}

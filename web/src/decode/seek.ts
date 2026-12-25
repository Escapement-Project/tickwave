// The look for a selected decoded item's previous or next of its kind past the window, as the
// stepper's ‹ and › ask where the window's items hold none: where to look, in what order, and when
// to stop. It does no looking itself: its host answers each step it asks for, and it says what to
// ask next. Held to testdata/view/seek.json, which egui's planner reads too.

/** The most windows a seek moves the view through past its own. */
export const SEEK_MOVES = 24;

/** Which way a seek looks. */
export type Which = "previous" | "next";

/** Where the row's counts say items of the kind start, the nearest stretch past a tick, and
 * whether those counts cover that way whole rather than stopping where the pass has come to. */
export interface Counted {
  readonly stretch: readonly [number, number] | null;
  readonly whole: boolean;
}

/** An item of the kind the window holds, on the axis. */
export interface SeekRow {
  readonly start: number;
  readonly end: number;
}

/** What a seek asks its host next: the row's stretch past `at`; the window `start..end` shown
 * and settled; the window's items of the kind listed; or, at its end, the item found, by its
 * place among those listed, with the window centred on it, or none, with the window to go back
 * to. */
export type SeekStep =
  | { readonly ask: "stretch"; readonly at: number }
  | { readonly ask: "show"; readonly start: number; readonly end: number }
  | { readonly ask: "list" }
  | { readonly found: number; readonly start: number; readonly end: number }
  | { readonly none: true; readonly start: number; readonly end: number };

/**
 * A seek from the window `from` for the item after, or before, the one selected, which starts at
 * `selected`, in a recording `length` ticks long. The view jumps, at its own width, to the nearest
 * stretch past it where the row's counts say items start, and lists them, halving the width where
 * the track counts its items there rather than drawing them. From a window without the selected
 * item, the first stretch is the nearest past that item. Where none is of the kind, it goes on
 * past. Within a stretch wider than the window, as counts a bucket coarser than the view give, and
 * past where the pass has come, which its tally can't say, each window is twice as wide as the
 * last. `SEEK_MOVES` moves at most. The one found is centred at the view's width; where none turns
 * up, the view goes back.
 */
export class Seek {
  readonly #next: boolean;
  readonly #from: { readonly start: number; readonly end: number };
  readonly #width: number;
  readonly #length: number;
  readonly #selected: number;
  #at: number;
  /** The stretch the last window lay in, and that window's width. */
  #last: readonly [number, number] | null = null;
  #wide: number;
  #moves = 0;
  #near = 0;
  #start = 0;
  #end = 0;

  constructor(which: Which, from: { readonly start: number; readonly end: number }, length: number, selected: number) {
    this.#next = which === "next";
    this.#from = { start: from.start, end: from.end };
    this.#width = from.end - from.start;
    this.#length = length;
    this.#selected = selected;
    const shown = from.start <= selected && selected < from.end;
    this.#at = !shown ? selected : this.#next ? from.end : from.start;
    this.#wide = this.#width;
  }

  /** The windows shown so far. */
  get moves(): number {
    return this.#moves;
  }

  /** The first step. */
  begin(): SeekStep {
    return this.#onward();
  }

  /** The row's counts past the tick the last step asked about; null where the kind isn't known
   * to the analysis. */
  stretched(counted: Counted | null): SeekStep {
    const stretch = counted?.stretch ?? null;
    if (!stretch && counted?.whole) return this.#none();
    // Unknown ahead of the pass: a stretch from here on.
    const [a, b] = stretch ?? (this.#next ? [this.#at, this.#length] : [0, this.#at]);
    this.#near = this.#next ? Math.max(this.#at, a) : Math.min(this.#at, b);
    const last = this.#last;
    this.#wide = last && last[0] === a && last[1] === b ? this.#wide * 2 : this.#width;
    this.#last = [a, b];
    return this.#show();
  }

  /** The window the last step asked for, settled: whether its track counts its items there rather
   * than drawing them. */
  shown(counted: boolean): SeekStep {
    if (!counted || this.#moves >= SEEK_MOVES) return { ask: "list" };
    this.#wide /= 2;
    return this.#show();
  }

  /** The window's items of the kind, in order. */
  listed(rows: readonly SeekRow[]): SeekStep {
    const next = this.#next;
    const sel = this.#selected;
    let found = -1;
    for (let i = 0; i < rows.length; i++) {
      if (next ? rows[i].start > sel : rows[i].start < sel) {
        found = i;
        if (next) break;
      }
    }
    if (found >= 0) {
      const row = rows[found];
      const middle = (row.start + row.end) / 2;
      return { found, start: middle - this.#width / 2, end: middle + this.#width / 2 };
    }
    this.#at = next ? this.#end : this.#start;
    return this.#onward();
  }

  #onward(): SeekStep {
    const more = this.#next ? this.#at < this.#length : this.#at > 0;
    if (this.#moves < SEEK_MOVES && more) return { ask: "stretch", at: this.#at };
    return this.#none();
  }

  #show(): SeekStep {
    const near = this.#near;
    [this.#start, this.#end] = this.#next ? [near, Math.min(this.#length, near + this.#wide)] : [Math.max(0, near - this.#wide), near];
    this.#moves++;
    return { ask: "show", start: this.#start, end: this.#end };
  }

  #none(): SeekStep {
    return { none: true, start: this.#from.start, end: this.#from.end };
  }
}

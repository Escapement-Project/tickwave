// Where the rows of a list stand that is too long to have them all. It has a part of them, those
// around the ones in sight, and by the counts how many come before and after. The reader scrolls one
// room for all of them: small moves go by rows, a jump of the bar goes to its share of the list.
//
// A row has a number, which it keeps from one part to the next, and so a place: a part that comes
// moves nothing on screen. Where the counts are exact its number is how many rows come before it;
// else, as where they count another kind's too, or the bytes of text, it is only told apart by it.

/** The most the room is high, CSS pixels: a browser holds no more than about 17.9 million. */
export const HIGHEST = 15_000_000;
/** What no wheel or key moves by at once, in heights of what shows: more is a jump of the bar. */
const JUMP = 4;

/** The rows there are of a list, and what the counts have beside them. */
export interface Part {
  /** How many rows there are. */
  readonly length: number;
  /** By the counts: how many come before them, how many they are themselves, and how many come after. */
  readonly before: number;
  readonly counted: number;
  readonly after: number;
  readonly exact: boolean;
}

export class Reel {
  /** The number of the first row there. */
  base = 0;
  /** Where the row with number 0 would stand in the room. */
  #origin = 0;
  #part: Part = { length: 0, before: 0, counted: 0, after: 0, exact: true };
  /** A row's height, and that of what shows. */
  #row = 1;
  #view = 0;
  /** Where the room was scrolled to when it last said. */
  #at = 0;

  get part(): Part {
    return this.#part;
  }

  /** One past the number of the last row there. */
  get end(): number {
    return this.base + this.#part.length;
  }

  get total(): number {
    const { before, counted, after } = this.#part;
    return before + counted + after;
  }

  /** How many the counts have for a row. */
  get #per(): number {
    const { length, counted } = this.#part;
    return length > 0 && counted > length ? counted / length : 1;
  }

  /** How many rows show. */
  get shown(): number {
    return this.#view / this.#row;
  }

  /** The numbers of the first row there is and of what is one past the last, as well as the counts
   * know: none there before it scrolls to them. */
  get least(): number {
    return this.base - this.#part.before / this.#per;
  }
  get most(): number {
    return this.end + this.#part.after / this.#per;
  }

  /** How high the room is. */
  get room(): number {
    return Math.min(HIGHEST, Math.ceil((this.most - this.least) * this.#row));
  }

  size(row: number, view: number): void {
    // The first in sight stays there.
    const top = this.top;
    [this.#row, this.#view] = [row, view];
    this.#origin = this.#at - top * row;
  }

  /** The number of the first row in sight, and how much of it is past. */
  get top(): number {
    return (this.#at - this.#origin) / this.#row;
  }

  /** Where row `u` stands in the room. */
  y(u: number): number {
    return this.#origin + u * this.#row;
  }

  /** How many rows come before `u` by the counts. */
  before(u: number): number {
    const { before, after } = this.#part;
    const [per, total] = [this.#per, this.total];
    const n = u >= this.end ? total - after + (u - this.end) * per : before + (u - this.base) * per;
    return Math.max(0, Math.min(total, n));
  }

  /** The number of the row with so many before it. */
  at(n: number): number {
    const { before, counted, after } = this.#part;
    const per = this.#per;
    return n > before + counted ? this.end + (n - (this.total - after)) / per : this.base + (n - before) / per;
  }

  /** Has `part` in place of the one before. `kept` is how many of the rows there were come before its
   * first, less than none where it begins above them; null where they have none in common, and what
   * is in sight is then found by the counts. Whether the rows keep their numbers. */
  take(part: Part, kept: number | null): boolean {
    const [was, u] = [this.#part, this.top];
    const n = this.before(u);
    this.#part = part;
    if (part.exact && was.exact) {
      this.base = part.before;
      return true;
    }
    if (!part.exact && kept !== null) {
      this.base += kept;
      return true;
    }
    const on = kept === null ? null : u - this.base - kept;
    this.base = Math.round(part.before / this.#per);
    this.#origin = this.#at - (on === null ? this.at(n) : this.base + on) * this.#row;
    return false;
  }

  /** The room is scrolled to `at`: by as many rows, or to that share of the list where that is a jump
   * no wheel makes. No further than the list goes. */
  scrolled(at: number): void {
    const by = Math.abs(at - this.#at);
    this.#at = at;
    // In a room for every row, each at its own place, the two are the same.
    if (by > JUMP * this.#view && !this.#even) {
      const rest = this.room - this.#view;
      const n = (at / Math.max(1, rest)) * (this.total - this.shown * this.#per);
      this.#origin = at - this.at(n) * this.#row;
    }
    this.#held();
  }

  get #even(): boolean {
    return this.#part.exact && this.room < HIGHEST && Math.abs(this.#origin) < 1;
  }

  /** Keeps the list's ends at what shows: rows past them are none, whatever the counts said. */
  #held(): void {
    const top = this.top;
    const to = Math.max(this.least, Math.min(this.most - this.shown, top));
    if (to !== top) this.#origin = this.#at - to * this.#row;
  }

  /** Where the room is to be scrolled to for the first row in sight to be `u`, no further than the
   * list goes, and for the bar to say where in the list that is. */
  to(u: number): number {
    const top = Math.max(this.least, Math.min(this.most - this.shown, u));
    const all = this.total - this.shown * this.#per;
    const share = all <= 0 ? 0 : Math.max(0, Math.min(1, this.before(top) / all));
    return this.#put(share * Math.max(0, this.room - this.#view), top);
  }

  #put(at: number, top: number): number {
    this.#at = at;
    this.#origin = at - top * this.#row;
    return at;
  }

  /** The browser scrolled to `at` where `to` said another: it holds whole pixels, or fractions. */
  is(at: number): void {
    const { top } = this;
    this.#put(at, top);
    // A row of a list that fits its room stays at its own place.
    if (this.#even) this.#origin = 0;
  }

  /** Where the bar is to go once the reader rests, for it to say where the first row in sight is; null
   * where it does. Moving by rows, it drifts from that in a list that is longer than its room, or
   * counted otherwise. */
  settles(): number | null {
    const [at, top] = [this.#at, this.top];
    const to = this.to(top);
    if (Math.abs(to - at) >= 1) return to;
    this.#put(at, top);
    return null;
  }

  /** Whether what shows isn't all there, or nears an end of what is. */
  get wants(): boolean {
    const { length, before, after } = this.#part;
    const [top, shown] = [this.top, this.shown];
    const margin = Math.max(length / 4, shown);
    return (before > 0 && top < this.base + margin) || (after > 0 && top + shown > this.end - margin);
  }
}

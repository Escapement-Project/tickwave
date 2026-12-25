// What a figure slides past when it shows short stretches of a long recording: those near the view,
// end to end with a break between two. A far stretch is brought up beside the ones in view and slid
// to, so the view always moves smoothly, however far the reader goes.

/** A stretch on the reel: which, and the ticks its start lies along it. */
export interface Piece {
  readonly i: number;
  readonly at: number;
}

export class Reel {
  /** The view's left edge along the reel, and its width. */
  at = 0;
  width: number;
  pieces: Piece[];
  readonly #lengths: readonly number[];
  readonly gap: number;

  /** `lengths` are the stretches', each at least a view long; `gap` is a break's. */
  constructor(lengths: readonly number[], gap: number, width: number, i: number) {
    [this.#lengths, this.gap, this.width] = [lengths, gap, width];
    this.pieces = [{ i, at: 0 }];
  }

  #end = (p: Piece): number => p.at + this.#lengths[p.i];

  /** Drops what the view has left, and brings up what it has come to. */
  #fill(): void {
    const { pieces, width } = this;
    const last = this.#lengths.length - 1;
    for (let p = pieces[0]; p.at > this.at && p.i > 0; p = pieces[0]) pieces.unshift({ i: p.i - 1, at: p.at - this.gap - this.#lengths[p.i - 1] });
    for (let p = pieces[pieces.length - 1]; this.#end(p) < this.at + width && p.i < last; p = pieces[pieces.length - 1]) pieces.push({ i: p.i + 1, at: this.#end(p) + this.gap });
    const [first, end] = [pieces[0], pieces[pieces.length - 1]];
    if (first.i === 0) this.at = Math.max(this.at, first.at);
    if (end.i === last) this.at = Math.min(this.at, this.#end(end) - width);
    this.pieces = pieces.filter((p) => this.#end(p) + this.gap > this.at && p.at - this.gap < this.at + width);
  }

  /** Slides by `ticks`. */
  slide(ticks: number): void {
    this.at += ticks;
    this.#fill();
  }

  /** How far the view is from having its left edge `share` of the way through stretch `i`'s views. */
  away(i: number, share: number): number {
    const within = share * (this.#lengths[i] - this.width);
    let piece = this.pieces.find((p) => p.i === i);
    if (!piece) {
      // Beside those in view, in place of any further on that way.
      const seen = this.pieces.filter((p) => this.#end(p) > this.at && p.at < this.at + this.width);
      const [first, last] = [seen[0], seen[seen.length - 1]];
      const on = i > last.i;
      // Between two in view: the reader has turned back over what was left out there.
      if (!on && i > first.i) return i - first.i > last.i - i ? this.#to(last, 0) : this.#to(first, 1);
      piece = { i, at: on ? this.#end(last) + this.gap : first.at - this.gap - this.#lengths[i] };
      this.pieces = on ? [...seen, piece] : [piece, ...seen];
    }
    return piece.at + within - this.at;
  }

  #to = (p: Piece, share: number): number => p.at + share * (this.#lengths[p.i] - this.width) - this.at;

  /** Shows stretch `i` alone, at once. */
  jump(i: number, share: number): void {
    this.pieces = [{ i, at: 0 }];
    this.at = share * (this.#lengths[i] - this.width);
    this.#fill();
  }

  /** The stretch at the view's middle, and how far through its views it is, 0 to 1. */
  where(): [i: number, share: number] {
    const middle = this.at + this.width / 2;
    const p = this.pieces.find((q) => middle < this.#end(q) + this.gap / 2) ?? this.pieces[this.pieces.length - 1];
    return [p.i, Math.min(1, Math.max(0, (this.at - p.at) / (this.#lengths[p.i] - this.width)))];
  }
}

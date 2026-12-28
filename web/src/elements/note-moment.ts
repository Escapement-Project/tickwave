// What happened while the note on the card lasted (moment.ts), as the decode worker says it. It is
// asked once the card shows a note, and again as the decode goes on, until nothing more can come.

import type { LaneAnswer, MomentAnswer } from "../decode/protocol.ts";
import type { ViewDecode } from "../decode/tracks.ts";
import { isAbort } from "../source.ts";

/** The ticks a note lies over, as they are drawn, and the channels it names. */
export interface NoteSpan {
  readonly start: number;
  readonly end: number;
  readonly channels: readonly string[];
}

export interface NoteMomentHost {
  decode(): ViewDecode | null;
  /** Whether the window shows some of it: else the decode says too little of it. */
  sees(n: NoteSpan): boolean;
  /** What the card is to show: null where there is nothing to say of it. */
  show(m: MomentAnswer | null): void;
  /** Has what lies `around` note `of` decoded too, once the reader has rested on it, and then asks
   * `again`. */
  reach(of: string, around: readonly [number, number] | null, again: () => Promise<void>): void;
  fail(e: unknown): void;
}

export class NoteMoment {
  readonly #host: NoteMomentHost;
  #note: NoteSpan | null = null;
  #key = "null";
  /** The last answer had all there is. */
  #whole = false;
  /** An ask is under way, and one more is wanted. */
  #asking: Promise<void> | null = null;
  #again = false;

  constructor(host: NoteMomentHost) {
    this.#host = host;
  }

  /** Whether a note is on the card. */
  get on(): boolean {
    return this.#note !== null;
  }

  /** Resolves once what it asked for has come. */
  get asked(): Promise<void> {
    return this.#asking ?? Promise.resolve();
  }

  /** The card shows note `n`, or none. Whether that is another. */
  of(n: NoteSpan | null): boolean {
    const key = JSON.stringify(n);
    if (key === this.#key) return false;
    [this.#note, this.#key] = [n, key];
    this.#host.show(null);
    this.stale();
    return true;
  }

  /** The decoders, or what the reader expects of them, are others. */
  stale(): void {
    this.#whole = false;
    this.wentOn();
  }

  /** The decode went on: there may be more to say. */
  wentOn(): void {
    if (!this.#note || this.#whole || !this.#host.decode()?.bound || !this.#host.sees(this.#note)) return;
    if (this.#asking) this.#again = true;
    else this.#asking = this.#ask().finally(() => {
      this.#asking = null;
      if (!this.#again) return;
      this.#again = false;
      this.wentOn();
    });
  }

  async #ask(): Promise<void> {
    const [note, decode] = [this.#note!, this.#host.decode()!];
    try {
      const m = await decode.noteMoment(note.start, note.end, note.channels);
      if (this.#note !== note || this.#host.decode() !== decode) return;
      const read = (l: LaneAnswer) => !l.provisional && (l.settled === null || l.settled >= m!.stretch[1] || l.stopped !== null);
      this.#whole = m === null || (m.lacks === null && m.beside.every((b) => read(b.lane)));
      this.#host.show(m);
      this.#host.reach(this.#key, m?.lacks ?? null, async () => {
        this.wentOn();
        await this.asked;
      });
    } catch (e) {
      if (!isAbort(e) && this.#note === note) this.#host.fail(e);
    }
  }
}

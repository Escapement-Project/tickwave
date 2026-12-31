// What a view's channels are called: by the name a page gave one, else the one its recording shows it
// under (`RecordingInfo.shown`).

import type { RecordingInfo } from "../source.ts";

/** A channel's name both ways: as a view draws it, and whole, as it's read out and copied. */
export interface Name {
  readonly shown: string;
  readonly whole: string;
}

type Named = Pick<RecordingInfo, "channels" | "shown">;

export class Names {
  #given: ReadonlyMap<string, string>;
  #info: Named | null;
  #shown: ReadonlyMap<string, string> = new Map();

  constructor(info: Named | null = null, given: ReadonlyMap<string, string> = new Map()) {
    [this.#info, this.#given] = [info, given];
    this.#call();
  }

  /** The names a page gave channels, by their recorded ones. */
  get given(): ReadonlyMap<string, string> {
    return this.#given;
  }

  set given(given: ReadonlyMap<string, string>) {
    this.#given = given;
    this.#call();
  }

  /** The recording that it's of. */
  set info(info: Named | null) {
    if (info?.channels === this.#info?.channels && info?.shown === this.#info?.shown) return;
    this.#info = info;
    this.#call();
  }

  /** The name each channel shows under, by its recorded one, where it's another. */
  get shown(): ReadonlyMap<string, string> {
    return this.#shown;
  }

  /** What the channel recorded as `name` is called. */
  of(name: string): Name {
    return { shown: this.#shown.get(name) ?? name, whole: this.#given.get(name) ?? name };
  }

  #call(): void {
    // One given to another channel is taken: this one goes by its whole name.
    const taken = new Set(this.#given.values());
    const short = (this.#info?.channels ?? []).flatMap((c, i): [string, string][] => {
      const shown = this.#info!.shown?.[i] ?? c.name;
      return shown === c.name || taken.has(shown) ? [] : [[c.name, shown]];
    });
    this.#shown = new Map([...short, ...this.#given]);
  }
}

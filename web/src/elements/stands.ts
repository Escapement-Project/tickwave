// How a reader has a view, where its recording has it some way too: what takes it to how it was
// saved, and back to how the reader had it.

import type { ValueRange } from "../render/scale.ts";
import type { MenuItem } from "./menu.ts";
import { wholeTicks } from "./showing.ts";
import { tr } from "../tr.ts";

export interface Stand {
  /** In ticks; null for all of it. */
  readonly window: { readonly start: number; readonly end: number } | null;
  /** The view's attributes. */
  readonly channels: string | null;
  readonly persistence: string | null;
  /** The channels shown of those the recording's stored view leaves out, and those the reader hid of
   * the others. */
  readonly shown: readonly string[];
  readonly hid: readonly string[];
  /** The same of the decoders, by their ids. */
  readonly decoders: { readonly shown: readonly string[]; readonly hid: readonly string[] };
  /** The decoders with their rows open, and the rows' order where the reader gave them one. */
  readonly open: readonly string[];
  readonly order: readonly string[] | null;
  /** The channels whose rows are kept at the top. */
  readonly kept: readonly string[];
  /** By the plot's channel or overlay. */
  readonly heights: readonly (readonly [number, number])[];
  readonly overlays: readonly (readonly [number, number])[];
  /** The channels with a row of how long each pulse lasts, by name, and the heights the reader gave those. */
  readonly lengths: readonly (readonly [string, number | null])[];
  readonly ranges: readonly (readonly [number, ValueRange])[];
  /** Whether the decoders run on the reader's settings, where the recording has some. */
  readonly mine: boolean;
}

/** Two that are one say the same: a window is saved in whole ticks. */
const said = (s: Stand) => JSON.stringify({ ...s, window: s.window && wholeTicks(s.window) });

export interface StandsHost {
  now(): Stand;
  saved(): Stand;
  stand(to: Stand): void;
}

export class Stands {
  readonly #host: StandsHost;
  /** How the reader had it before it went to how it was saved. */
  #had: Stand | null = null;

  constructor(host: StandsHost) {
    this.#host = host;
  }

  forget(): void {
    this.#had = null;
  }

  /** The entry that goes from the one to the other, in the native viewer's words. */
  entry(): MenuItem {
    const [now, saved, had] = [this.#host.now(), this.#host.saved(), this.#had];
    const differs = said(now) !== said(saved);
    if (had && !differs) {
      return {
        label: tr("Go back to how I had the view"),
        run: () => {
          this.#had = null;
          this.#host.stand(had);
        },
      };
    }
    return {
      label: tr("Reset the view to how it was saved"),
      disabled: !differs,
      why: tr("Nothing differs from how it was saved"),
      run: () => {
        this.#had = now;
        this.#host.stand(saved);
      },
    };
  }
}

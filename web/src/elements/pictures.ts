// Small traces beside a form's fields: each of one channel, over a stretch of the recording.

import type { Palette } from "../palette.ts";
import type { ValueRange } from "../render/scale.ts";
import { SmallTraces, type Recorded } from "../render/small.ts";

/** The recording the pictures are of, and the colours. */
export interface Pictured extends Recorded {
  readonly palette: Palette;
}

interface Picture {
  readonly traces: SmallTraces;
  channel: string | null;
  stretch: readonly [number, number];
}

export class Pictures {
  readonly #of: () => Pictured | null;
  readonly #fail: (e: unknown) => void;
  readonly #all = new Map<HTMLCanvasElement, Picture>();

  constructor(of: () => Pictured | null, fail: (e: unknown) => void) {
    [this.#of, this.#fail] = [of, fail];
  }

  /** Channel `channel` from `stretch`'s one tick to the other in `canvas`, which its styles size, or
   * nothing for null. `told` hears each time it has more to show. */
  draw(canvas: HTMLCanvasElement, channel: string | null, stretch: readonly [number, number], told?: () => void): void {
    let p = this.#all.get(canvas);
    if (!p) {
      const show = () => {
        this.#show(canvas);
        told?.();
      };
      this.#all.set(canvas, (p = { traces: new SmallTraces({ changed: show, fail: this.#fail }), channel: null, stretch }));
    }
    if (channel !== p.channel) canvas.width = 0;
    Object.assign(p, { channel, stretch });
    this.#show(canvas);
  }

  /** The least and greatest of the analog channel in `canvas`, null until it is known. */
  reach(canvas: HTMLCanvasElement): ValueRange | null {
    return this.#all.get(canvas)?.traces.reach ?? null;
  }

  /** Nothing is drawn any more, and nothing read. */
  clear(): void {
    for (const { traces } of this.#all.values()) traces.take(null, []);
    this.#all.clear();
  }

  #show(canvas: HTMLCanvasElement): void {
    const [p, of] = [this.#all.get(canvas), this.#of()];
    if (!p || !of) return;
    const index = of.info.channels.findIndex((c) => c.name === p.channel);
    p.traces.take(index < 0 ? null : of, index < 0 ? [] : [index]);
    const [start, end] = p.stretch;
    if (index >= 0) p.traces.show([{ key: "whole", start, end, canvas, plain: true }], [0, Math.max(1, end - start)], canvas.clientWidth, canvas.clientHeight, of.palette);
  }
}

// The small pictures the page has beside its fields for a capture that isn't saved: of its
// channels, and of one tried out before it is added, which the page converts to a file of its own.

import { formatValue } from "../readouts.ts";
import type { RecordingInfo } from "../source.ts";
import { WasmSource } from "../wasm/client.ts";
import { Pictures, type Pictured } from "./pictures.ts";

/** Hears the greatest and least of the analog channel drawn, in words, once they are known. */
export type Reach = (greatest: string, least: string) => void;

export interface CapturePictures {
  /** Draws the whole of the capture's channel `name` in `canvas`, which its styles size. */
  draw(canvas: HTMLCanvasElement, name: string): void;
  /** Draws the whole of channel `name` of the recording in `file`, in place of the one tried before. */
  tried(canvas: HTMLCanvasElement, file: File, name: string, reach: Reach): Promise<void>;
  /** Nothing is drawn any more, and nothing read. */
  clear(): void;
}

let tries = 0;

export class SmallCapture implements CapturePictures {
  readonly #of: () => Pictured | null;
  readonly #own: Pictures;
  readonly #trials: Pictures;
  #trial: { readonly source: WasmSource; readonly info: RecordingInfo } | null = null;

  /** `of` gives the capture as the view shows it. */
  constructor(of: () => Pictured | null, fail: (e: unknown) => void) {
    this.#of = of;
    this.#own = new Pictures(of, fail);
    this.#trials = new Pictures(() => {
      const palette = of()?.palette;
      return this.#trial && palette ? { ...this.#trial, palette } : null;
    }, fail);
  }

  draw(canvas: HTMLCanvasElement, name: string): void {
    this.#own.draw(canvas, name, [0, this.#of()?.info.length ?? 1]);
  }

  async tried(canvas: HTMLCanvasElement, file: File, name: string, reach: Reach): Promise<void> {
    const source = new WasmSource(`tickwave-trial:${++tries}`, { file });
    const asked = tries;
    const info = await source.info();
    if (asked !== tries) return source.close();
    this.#letGo();
    this.#trial = { source, info };
    const c = info.channels.find((c) => c.name === name);
    this.#trials.draw(canvas, name, [0, info.length], () => {
      const r = this.#trials.reach(canvas);
      if (r && c?.kind === "analog") reach(formatValue(r.hi, c.resolution, c.unit, c.significant), formatValue(r.lo, c.resolution, c.unit, c.significant));
    });
  }

  clear(): void {
    ++tries;
    this.#own.clear();
    this.#letGo();
  }

  #letGo(): void {
    this.#trials.clear();
    this.#trial?.source.close();
    this.#trial = null;
  }
}

// The window of time a figure shows: panned and zoomed by hand, or gliding to a place.

import { animate, ease } from "./stage.ts";

export class Span {
  from = 0;
  width: number;
  readonly length: number;
  readonly narrowest: number;
  readonly #changed: () => void;
  readonly #hold: (from: number, width: number) => [number, number];
  #halt: (() => void) | null = null;

  /** `hold` gives the window shown for one asked for, where the figure can't show every one. */
  constructor(length: number, narrowest: number, changed: () => void, hold = (from: number, width: number): [number, number] => [from, width]) {
    [this.length, this.width, this.narrowest, this.#changed, this.#hold] = [length, length, narrowest, changed, hold];
  }

  get to(): number {
    return this.from + this.width;
  }

  set(from: number, width: number): void {
    [from, width] = this.#hold(from, Math.min(this.length, Math.max(this.narrowest, width)));
    this.width = width;
    this.from = Math.min(this.length - this.width, Math.max(0, from));
    this.#changed();
  }

  /** Pans by a share of the window. */
  pan(share: number): void {
    this.stop();
    this.set(this.from + share * this.width, this.width);
  }

  /** Zooms by `factor`, above 1 to a narrower window, about `share` of the way across it. */
  zoom(factor: number, share: number): void {
    this.stop();
    const tick = this.from + share * this.width;
    const width = Math.min(this.length, Math.max(this.narrowest, this.width / factor));
    this.set(tick - share * width, width);
  }

  /** Glides to `width` ticks about `tick`, which comes to `share` of the way across. */
  glide(tick: number, width: number, ms: number, share = 0.5, done?: () => void): void {
    this.stop();
    const [w0, s0] = [this.width, (tick - this.from) / this.width];
    this.#halt = animate(ms, (t) => {
      const e = ease(t);
      const w = w0 * (width / w0) ** e;
      this.set(tick - (s0 + (share - s0) * e) * w, w);
    }, () => {
      this.#halt = null;
      done?.();
    });
  }

  stop(): void {
    this.#halt?.();
    this.#halt = null;
  }

  /** The keys the viewer pans and zooms with; whether `e` was one. */
  key(e: KeyboardEvent): void {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    if (e.key === "ArrowLeft") this.pan(-1 / 8);
    else if (e.key === "ArrowRight") this.pan(1 / 8);
    else if (e.key === "+" || e.key === "=" || e.key === "ArrowUp") this.zoom(1.5, 0.5);
    else if (e.key === "-" || e.key === "ArrowDown") this.zoom(1 / 1.5, 0.5);
    else if (e.key === "Home" || e.key === "0") this.glide(this.length / 2, this.length, 600);
    else return;
    e.preventDefault();
  }
}

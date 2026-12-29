// A finger that rests on the plot reads what is under it, as a mouse does by passing over, and goes on
// reading where it goes from there. One that moves first pans.

import { DRAG_PX } from "./base.ts";

/** How long it rests before it reads, ms: half of what asks for a menu (menu.ts), which opens over the
 * reading where the finger hasn't moved by then. */
const READS_MS = 250;

export interface RestingHost {
  /** Reads at a finger on screen. */
  read(at: { readonly clientX: number; readonly clientY: number }): void;
  /** The reading goes. */
  left(): void;
}

export class Resting {
  readonly #host: RestingHost;
  #finger: { readonly id: number; readonly x: number; readonly y: number } | null = null;
  #timer = 0;
  #reads = false;
  #moved = false;
  #under = false;

  constructor(host: RestingHost) {
    this.#host = host;
  }

  /** Whether it reads now. */
  get reads(): boolean {
    return this.#reads;
  }

  /** Whether its reading stands under a menu, whether the finger is still down or not. */
  get under(): boolean {
    return this.#under;
  }

  /** A finger came down where it can come to read. */
  down({ pointerId: id, clientX, clientY }: PointerEvent): void {
    this.stop();
    this.#finger = { id, x: clientX, y: clientY };
    this.#timer = window.setTimeout(() => {
      this.#reads = true;
      this.#host.read({ clientX, clientY });
    }, READS_MS);
  }

  /** Whether the move is a reading finger's, and so nothing else's. */
  move(e: PointerEvent): boolean {
    const f = this.#finger;
    if (f?.id !== e.pointerId) return false;
    const far = Math.hypot(e.clientX - f.x, e.clientY - f.y) >= DRAG_PX;
    if (!this.#reads) {
      if (far) this.stop();
      return false;
    }
    if (this.#under) return true;
    this.#moved ||= far;
    this.#host.read(e);
    return true;
  }

  /** The finger lifted, or the browser took it: whether it had gone somewhere reading, and so pressed
   * nothing. */
  up(e: PointerEvent): boolean {
    if (this.#finger?.id !== e.pointerId) return false;
    const moved = this.#moved;
    this.#finger = null;
    if (!this.#under) this.stop();
    return moved;
  }

  /** A menu opens under the finger, or it shut: the reading stays while it is open. */
  menu(open: boolean): void {
    if (open) this.#under = this.#reads;
    else if (this.#under) this.stop();
  }

  stop(): void {
    clearTimeout(this.#timer);
    const read = this.#reads;
    this.#finger = null;
    this.#reads = this.#moved = this.#under = false;
    if (read) this.#host.left();
  }
}

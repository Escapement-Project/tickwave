// Where a view has been, for its back and forward. A place is a window the view rested on: a pan or
// a run of zooms is one move, however many windows it goes through. The native viewer's
// (`crates/present/src/trail.rs`) is held to the same table, testdata/view/trail.json.

/** How long a window stays to be a place, in milliseconds. */
export const RESTS = 450;
/** The most places behind. */
export const PLACES_AT_MOST = 60;

/** Ticks [start, end). */
export interface Window {
  readonly start: number;
  readonly end: number;
}

export class Trail {
  #behind: Window[] = [];
  #ahead: Window[] = [];
  /** The window shown last, and since when: null where it is a place however short it stays. */
  #last: { readonly window: Window; readonly since: number | null } | null = null;

  /** The view shows `window` at `now`, in milliseconds of any clock: called for every window it
   * shows, or for each frame. */
  shows(window: Window, now: number): void {
    const last = this.#last;
    if (!last) {
      this.follows(window);
      return;
    }
    if (last.window.start === window.start && last.window.end === window.end) return;
    if (last.since === null || now - last.since >= RESTS) {
      this.#behind.push(last.window);
      if (this.#behind.length > PLACES_AT_MOST) this.#behind.shift();
      this.#ahead = [];
    }
    this.#last = { window, since: now };
  }

  /** The view shows `window` for following a recording as it grows, which is no move of a
   * reader's: the one it lets go at is a place. */
  follows(window: Window): void {
    this.#last = { window, since: null };
  }

  /** The window to go back to. */
  back(): Window | null {
    return this.#go(this.#behind, this.#ahead);
  }

  forward(): Window | null {
    return this.#go(this.#ahead, this.#behind);
  }

  #go(from: Window[], to: Window[]): Window | null {
    const window = from.pop();
    if (!window) return null;
    if (this.#last) to.push(this.#last.window);
    this.#last = { window, since: null };
    return window;
  }

  /** Whether there is anywhere to go back to, and forward. */
  get leads(): readonly [boolean, boolean] {
    return [this.#behind.length > 0, this.#ahead.length > 0];
  }
}

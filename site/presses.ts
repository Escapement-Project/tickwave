// Which press of the reader's a change comes of, for Undo: a drag is one, and so is a run of arrow keys on
// one thing, or of the wheel.

const ALONG = { ArrowLeft: "x", ArrowRight: "x", ArrowUp: "y", ArrowDown: "y" } as const;
const HELD = ["Shift", "Control", "Alt", "Meta"];

const typed = (e: Event): HTMLInputElement | HTMLTextAreaElement | null => {
  const [at] = e.composedPath();
  return at instanceof HTMLInputElement || at instanceof HTMLTextAreaElement ? at : null;
};

export class Presses {
  /** The one that whatever changes now comes of. */
  now = 0;
  /** Whether a pointer is down. */
  down = false;
  /** What it was, where more of the same goes on with it, and at what. */
  #run: { readonly of: string; readonly at: EventTarget | undefined } | null = null;
  /** It came by a pointer or a key, whose click is no press of its own. */
  #clicks = false;
  /** What the field the reader is in said as they came to it. */
  #said = "";

  /** `over` hears that a pointer is up again. */
  constructor(over: () => void) {
    const hear = <K extends keyof DocumentEventMap>(type: K, f: (e: DocumentEventMap[K]) => void) => document.addEventListener(type, f, { capture: true, passive: true });
    hear("pointerdown", () => {
      this.down = true;
      this.#clicks = true;
      this.next();
    });
    for (const type of ["pointerup", "pointercancel"] as const)
      hear(type, () => {
        this.down = false;
        over();
      });
    hear("keydown", (e) => {
      if (e.repeat || HELD.includes(e.key)) return;
      this.#clicks = true;
      const along = ALONG[e.key as keyof typeof ALONG];
      this.next(along && { of: along, at: e.composedPath()[0] });
    });
    hear("wheel", (e) => this.next({ of: "wheel", at: e.composedPath()[0] }));
    // One made by a program, as a screen reader's is.
    hear("click", () => {
      if (!this.#clicks) this.next();
      this.#clicks = false;
    });
    // Leaving a field takes in what was typed there, and what the press that left it does is another change.
    hear("focusin", (e) => (this.#said = typed(e)?.value ?? ""));
    hear("focusout", (e) => {
      const at = typed(e);
      if (at && at.value !== this.#said) this.next();
    });
  }

  /** The next press, but where `run` goes on with one. */
  next(run: { readonly of: string; readonly at: EventTarget | undefined } | null = null): number {
    if (run === null || this.#run?.of !== run.of || this.#run.at !== run.at) this.now++;
    this.#run = run;
    return this.now;
  }
}

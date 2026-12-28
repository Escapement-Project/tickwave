// The keys a view answers, on a sheet over it.

import { zoomKey } from "./base.ts";
import { el } from "./dom.ts";
import { icon } from "./icons.ts";

/** Each line's keys, apart by two spaces, and what they do. */
const keys = (): readonly (readonly [string, string])[] => [
  ["/", "Find anything"],
  ["N  P", "The next one, the one before"],
  ["Backspace", "Back to what was shown before, with Shift forward again"],
  ["Home", "The whole recording"],
  ["←  →", "Move along, further with Shift"],
  ["↑  ↓", "Zoom in and out"],
  [`${zoomKey()} wheel`, "Zoom at the pointer; the wheel alone does once the plot is pressed"],
  ["Enter", "Put a cursor, with Shift the second"],
  [",  .", "A to the edge before, the edge after"],
  ["<  >", "B to the edge before, the edge after"],
  ["M", "What each channel does from A to B"],
  ["E", "Every pair of edges like A and B"],
  ["Esc", "Shut what is open, take the cursors away"],
  ["?", "These keys"],
];

// Its look is the decoder dialog's (DIALOG_CSS).
export const KEYS_CSS = `
.keys-dialog { width: min(31em, calc(100vw - 32px)); }
.keys-dialog .title { display: flex; align-items: center; justify-content: space-between; margin-bottom: 8px; font-size: 15px; }
.keys-dialog .title button { display: grid; place-items: center; width: 28px; height: 28px; min-height: 0; padding: 0; border: 0; background: none; color: inherit; }
.keys-dialog .title button:hover { background: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); }
.keys-dialog dl { display: grid; grid-template-columns: max-content minmax(0, 1fr); gap: 7px 16px; margin: 0; }
.keys-dialog dd { margin: 0; }
.keys-dialog kbd { display: inline-block; padding: 2px 5px; border: 1px solid var(--rule, GrayText); border-radius: 4px; font: 500 11px/14px var(--font-figures, ui-monospace, monospace); }
.keys-dialog kbd + kbd { margin-left: 4px; }
`;

/** The list over the view whose shadow root is `into`. */
export class KeysList {
  readonly #into: ShadowRoot;
  #close: (() => void) | null = null;

  constructor(into: ShadowRoot) {
    this.#into = into;
  }

  /** Opened, or shut where it is open; `back` gets the focus once it shuts. */
  press(back: () => HTMLElement): void {
    if (this.#close) return this.#close();
    this.#close = open(this.#into, () => {
      this.#close = null;
      back().focus({ preventScroll: true });
    });
  }

  shut(): void {
    this.#close?.();
  }
}

/** Opens it; pressed there again, `?` shuts it. `closed` is told once it has gone. */
function open(into: ShadowRoot, closed: () => void): () => void {
  const dialog = el("dialog", "decoder-dialog keys-dialog");
  dialog.setAttribute("part", "keys-dialog");
  dialog.setAttribute("aria-label", "Keys");
  const close = () => {
    if (!dialog.isConnected) return;
    dialog.remove();
    closed();
  };
  const shut = el("button", null);
  Object.assign(shut, { type: "button", ariaLabel: "Shut", title: "Shut" });
  shut.append(icon("close"));
  shut.addEventListener("click", close);
  const title = el("div", "title", "Keys");
  title.append(shut);
  const list = el("dl", null);
  for (const [names, does] of keys()) {
    const dt = el("dt", null);
    dt.append(...names.split("  ").map((k) => el("kbd", null, k)));
    list.append(dt, el("dd", null, does));
  }
  dialog.append(title, list);
  dialog.addEventListener("keydown", (e) => {
    if (e.key !== "?" && e.key !== "Escape") return;
    e.preventDefault();
    e.stopPropagation();
    close();
  });
  dialog.addEventListener("cancel", (e) => {
    e.preventDefault();
    close();
  });
  // A press beside it is on the dialog itself, whose padding is its own.
  dialog.addEventListener("pointerdown", (e) => {
    const r = dialog.getBoundingClientRect();
    if (e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom) close();
  });
  into.append(dialog);
  dialog.showModal();
  return close;
}

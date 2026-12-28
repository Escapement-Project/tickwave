// What the Open page's corner drops down: a sheet at the button that opens it, or on a phone over
// the window's foot. The same button shuts it, as do its ×, Escape, and a press or the focus going
// elsewhere. It stands in the page rather than in the view, whose keys then leave its fields alone.

import { icon, type IconName } from "../web/src/elements/icons.ts";
import { keepBy, type Placement } from "../web/src/elements/keep-by.ts";
import type { MenuItem } from "../web/src/elements/menu.ts";

export function closeButton(shut: () => void): HTMLButtonElement {
  const b = Object.assign(document.createElement("button"), { type: "button", className: "close", title: "Shut", ariaLabel: "Shut" });
  b.append(icon("close"));
  b.addEventListener("click", shut);
  return b;
}

/** What a sheet does beside opening and shutting. */
export interface SheetMore {
  /** Whether a press on what lies along `path`, or the focus going there, leaves it open. */
  readonly keeps?: (path: readonly EventTarget[]) => boolean;
  readonly onShut?: () => void;
}

export class Sheet {
  readonly el: HTMLElement;
  #button: HTMLElement;
  #at: HTMLElement;
  readonly #placement: Placement;
  readonly #fill: () => void;
  readonly #more: SheetMore;
  #stop: (() => void) | null = null;

  /** `el`, whose `.top` gets its ×, opened by `button` and standing by `at`. `fill` puts in it what
   * it says now, each time it opens. */
  constructor(el: HTMLElement, button: HTMLElement, at: HTMLElement, placement: Placement, fill: () => void, more: SheetMore = {}) {
    [this.el, this.#button, this.#at, this.#placement, this.#fill, this.#more] = [el, button, at, placement, fill, more];
    el.querySelector(".top")!.append(closeButton(() => this.shut(true)));
    const left = (path: readonly EventTarget[]) => {
      if (!path.includes(el) && !path.includes(this.#button) && !more.keeps?.(path)) this.shut(false);
    };
    el.addEventListener("focusout", (e) => {
      const to: EventTarget[] = [];
      for (let n = e.relatedTarget as Node | null; n; n = n.parentNode) to.push(n);
      if (to.length > 0) left(to);
    });
    // The click as well, for a button pressed with a key; a script's own opens a file chooser.
    for (const type of ["pointerdown", "click"]) document.addEventListener(type, (e) => e.isTrusted && left(e.composedPath()), true);
    // Caught on its way down: what is open in the view stays, which leaves a key taken be.
    document.addEventListener("keydown", (e) => {
      if (e.key !== "Escape" || !this.open || document.querySelector("dialog[open]")) return;
      e.preventDefault();
      this.shut(true);
    }, true);
  }

  get open(): boolean {
    return !this.el.hidden;
  }

  /** Opened by `button` from now on, and standing by `at`. */
  move(button: HTMLElement, at: HTMLElement): void {
    this.shut(false);
    [this.#button, this.#at] = [button, at];
  }

  toggle(): void {
    if (this.open) this.shut(true);
    else this.show();
  }

  show(): void {
    if (this.open) return this.#fill();
    this.#fill();
    this.el.hidden = false;
    this.el.scrollTop = 0;
    this.#button.setAttribute("aria-expanded", "true");
    this.#stop = keepBy(this.#at, this.el, this.#placement);
    this.el.focus({ preventScroll: true });
  }

  /** Put away, with `focus` the focus back on its button. */
  shut(focus: boolean): void {
    if (!this.open) return;
    if (focus) this.#button.focus({ preventScroll: true });
    this.el.hidden = true;
    this.#button.setAttribute("aria-expanded", "false");
    this.#stop?.();
    this.#stop = null;
    this.#more.onShut?.();
  }
}

/** A line of a sheet that does something, with its mark; `on` for one that shows or puts away
 * what it names. */
export interface Entry extends MenuItem {
  readonly icon: IconName;
  readonly id?: string;
  readonly on?: boolean;
}

/** `groups` of entries in `into`, a rule between them. `before` is told before one runs. */
export function putEntries(into: HTMLElement, groups: readonly (readonly (Entry | null)[])[], before: () => void): void {
  const made = groups.map((group) =>
    group.filter((e) => e !== null).map((e) => {
      const b = Object.assign(document.createElement("button"), { type: "button", id: e.id ?? "", title: e.title ?? "" });
      const more = e.disabled ? e.why : (e.shows ?? e.keys);
      b.append(icon(e.icon), Object.assign(document.createElement("span"), { textContent: e.label }));
      if (more) b.append(Object.assign(document.createElement(e.disabled ? "span" : "kbd"), { className: "more", textContent: more }));
      if (e.on !== undefined) b.setAttribute("aria-expanded", String(e.on));
      if (e.disabled) b.setAttribute("aria-disabled", "true");
      b.addEventListener("click", () => {
        if (e.disabled) return;
        before();
        e.run();
      });
      return b;
    }),
  );
  into.replaceChildren(
    ...made.filter((g) => g.length > 0).map((g) => {
      const div = Object.assign(document.createElement("div"), { className: "group" });
      div.append(...g);
      return div;
    }),
  );
}
